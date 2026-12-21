# -*- coding: utf-8 -*-
"""TRACTION / a continuous rubber-steel instrument for Pythonista 3.

Run normally in Pythonista; desktop: python traction.py --demo preview.wav
Requires only NumPy (bundled in Pythonista), ui and objc_util on iOS.
No audio assets, pre-rendered source, playback head or waveform loops.

The steel structural and acoustic propagation kernels are adapted from
Contact Field; the excitation and physical contact engine are new.
All numerical parameters are representative, not calibrated to a particular
rubber compound or measured source. Output gain is a listening gain.
"""
from collections import deque, namedtuple
from contextlib import contextmanager
from copy import deepcopy
from functools import lru_cache
from itertools import product
import ctypes
import heapq
import itertools
import json
import math
import numpy as np
import os
import queue
import tempfile
import threading
import time
import uuid
import wave



# Representative room-temperature alloy properties. Loss and relative surface
# hardness are acoustic design parameters and can vary with heat treatment.
Material = namedtuple('Material', 'young density poisson loss hardness')
MATERIALS = {
    'Steel': Material(200e9, 7850., .29, .00045, .91),
    'Aluminum': Material(69e9, 2700., .33, .00079, .47),
    'Brass': Material(103e9, 8500., .34, .00086, .54),
    'Bronze': Material(110e9, 8700., .34, .00027, .67),
    'Copper': Material(117e9, 8960., .34, .00165, .32),
    'Titanium': Material(114e9, 4430., .34, .00054, .81),
}

# At size 1, flat shapes use width and thickness. Pipe uses outside
# diameter and wall thickness. Rod uses its diameter. Units are metres.
SHAPES = {
    'Blade': (.038, .0045),
    'Pipe': (.048, .0016),
    '2×4 bar': (.1016, .0508),
    'Rod': (.021, .021),
}

def section_label(shape, size):
    """Transverse dimensions in millimetres, including the pipe wall."""
    width, depth = (1000. * size * x for x in SHAPES[shape])
    if shape == 'Pipe':
        return 'Ø {:g} mm · {:g} mm wall'.format(round(width, 1), round(depth, 2))
    if shape == 'Rod':
        return 'Ø {:g} mm'.format(round(width, 1))
    return '{:g} × {:g} mm'.format(round(width, 1), round(depth, 2))



def _beam_trial(x, count):
    """Free-beam Ritz basis and second derivatives in unit-length coordinates."""
    cols = [np.ones_like(x), 2 * x - 1]
    curv = [np.zeros_like(x), np.zeros_like(x)]
    roots = (4.730040745, 7.853204624, 10.99560784, 14.13716549)
    for j in range(count):
        beta = roots[j] if j < 4 else (j + 1.5) * math.pi
        u, h = (x - .5) * beta, .5 * beta
        if j % 2:
            edge = np.sinh(u) / math.sinh(h)
            wave = np.sin(u) / math.sin(h)
        else:
            edge = np.cosh(u) / math.cosh(h)
            wave = np.cos(u) / math.cos(h)
        cols.append(.5 * (edge + wave))
        curv.append(.5 * beta ** 2 * (edge - wave))
    return np.stack(cols), np.stack(curv)


def _beam_family(x, weights, area, inertia, young, density, poisson, length,
                 tip_mass, nyquist):
    """Variable-EI beam, including rigid translation and rotation in the basis."""
    straight_speed = math.sqrt(young / density)
    typical_radius = float(np.sqrt(np.min(inertia / area)))
    estimate = length / math.pi * math.sqrt(2 * math.pi * nyquist /
                                             (straight_speed * typical_radius))
    count = max(8, min(42, int(estimate * 1.35) + 7))
    B, C = _beam_trial(x, count)
    M = ((B * (density * area * length * weights)) @ B.T +
         tip_mass * np.outer(B[:, 0], B[:, 0]))
    K = (C * (young * inertia * weights / length ** 3)) @ C.T
    # Generalized symmetric eigenproblem, using only NumPy LAPACK.
    chol = np.linalg.cholesky(M)
    left = np.linalg.solve(chol, K)
    symmetric = np.linalg.solve(chol, left.T).T
    eig, vec = np.linalg.eigh(.5 * (symmetric + symmetric.T))
    coef = np.linalg.solve(chol.T, vec[:, 2:])
    profiles = coef.T @ B
    normalization = np.max(np.abs(profiles), axis=1)
    profiles /= normalization[:, None]
    masses = 1. / normalization ** 2
    freq_eb = np.sqrt(np.maximum(0., eig[2:])) / (2 * math.pi)
    # Rotary inertia / shear correction to the Euler-Bernoulli spectrum.
    radius = np.sqrt((profiles ** 2 @ (weights * inertia)) /
                     (profiles ** 2 @ (weights * area)))
    k2 = 2 * math.pi * freq_eb / (straight_speed * radius)
    freqs = freq_eb / np.sqrt(1 + k2 * radius ** 2 *
                               (1 + 2 * (1 + poisson) / .85))
    return freqs, profiles, masses


class StructuralPort:
    """Orthogonal point-force projections. Modal displacements use metres."""

    def __init__(self, body, position):
        self.body = body
        self.position = min(1., max(0., float(position)))
        row = self.position * (body._shape.shape[1] - 1)
        i = min(int(row), body._shape.shape[1] - 2)
        frac = row - i
        profile = (1 - frac) * body._shape[:, i] + frac * body._shape[:, i + 1]
        self.normal = profile * body._normal
        self.tangent = profile * body._tangent
        self._kernels = {}

    def state(self):
        dirs = np.stack((self.normal, self.tangent))
        return dirs @ self.body.q, dirs @ self.body.v


def _section_profile(shape, width, depth, positions):
    """Outer profile, area and bending inertias used by mass and vibration."""
    W, H, x = width, depth, positions
    blade = shape == 'Blade'
    rect = blade or shape == '2×4 bar'
    w = W * (1 - .26 * x - .36 * x ** 7) if blade else np.full_like(x, W)
    h = H * (1 - .38 * x) if blade else np.full_like(x, H)
    if rect:
        A = w * h
        inertia = (A * h * h / 12., A * w * w / 12.)
    else:
        inner = W - 2 * H if shape == 'Pipe' else 0.
        A = np.full_like(x, math.pi * (W ** 2 - inner ** 2) / 4)
        I = A * (W ** 2 + inner ** 2) / 16.
        inertia = I, I
    return w, h, A, inertia


def specimen_mass(material, shape, length, size=1.):
    alloy = MATERIALS[material]
    width, depth = (s * size for s in SHAPES[shape])
    x = np.linspace(0., 1., 257)
    _, _, area, _ = _section_profile(shape, width, depth, x)
    mean_area = (.5 * (area[0] + area[-1]) + np.sum(area[1:-1])) / (len(x)-1)
    shaft, hilt = _mass_parts(shape, length, alloy.density, mean_area)
    return shaft + hilt


def _mass_parts(shape, length, density, mean_area):
    shaft = length * density * mean_area
    return shaft, .22 * shaft if shape == 'Blade' else 0.


class StructuralBody:
    """Mechanical resonances plus two directional far-field pressure patches.

    Each output column represents part of the radiating surface (centered at
    one-quarter and three-quarters of the object's length). Per direction the
    scale is approximate pascals at one metre. Propagation delay is external.
    """

    block = 512

    def __init__(self, material, shape, length, size, sr, view_angle):
        alloy = MATERIALS[material]
        self.material, self.shape = material, shape
        self.length = float(length)
        self.width, self.depth = (v * size for v in SHAPES[shape])
        self.young, self.poisson = alloy.young, alloy.poisson
        self.hardness, self.density = alloy.hardness, alloy.density
        self.sample_rate = int(sr)
        if (not all(math.isfinite(v) and v > 0 for v in (self.length, self.width, self.depth))
                or self.sample_rate < 8000 or not math.isfinite(view_angle)):
            raise ValueError('Invalid dimensions, sample rate or viewing angle')
        L, W, H = self.length, self.width, self.depth
        x = np.linspace(0., 1., 257)
        weights = np.full_like(x, 1. / (len(x) - 1))
        weights[[0, -1]] *= .5
        c = math.sqrt(alloy.young / alloy.density)
        shear = alloy.young / (2. * (1. + alloy.poisson))
        cs = math.sqrt(shear / alloy.density)
        limit = .465 * sr
        blade = shape == 'Blade'
        rect = blade or shape == '2×4 bar'
        # Continuous taper then a rounded end, with a compact hilt mass. Other
        # sections are uniform. The blade coordinates describe an equivalent beam.
        w, h, A, inertia = _section_profile(shape, W, H, x)
        shaft_mass, hilt_mass = _mass_parts(shape, L, alloy.density, weights @ A)
        self.mass = shaft_mass + hilt_mass
        self.center_fraction = float(L * alloy.density * (weights @ (A * x)) / self.mass)
        self.transverse_inertia = float(L * alloy.density * (weights @
            (A * ((x - self.center_fraction) * L)**2 + .5 * (inertia[0] + inertia[1]))))
        self.transverse_inertia += hilt_mass * (self.center_fraction * L)**2
        self._all_modes = []
        self.view_angle = float(view_angle)
        sinview = math.sin(view_angle)
        broadside = abs(math.cos(view_angle))
        # Approximate pose: roll of the flat face about the long axis relative
        # to a listener in the transverse plane. Inclination is independent.
        roll = .80
        lateral_ray = broadside * math.sin(roll)
        face_ray = broadside * math.cos(roll)
        # Radiation towards the listener is integrated over each half. Opposite
        # parts of a high-order mode can cancel; their far-field ray projection
        # depends on acoustic wavelength and the viewing angle. A finite aperture
        # also weakens long-wavelength radiation from an unbaffled, two-sided body.
        sx = (x - .5) * L
        halves = (x <= .5, x >= .5)
        half_weights = [weights * mask for mask in halves]
        for value in half_weights:
            value[len(x)//2] *= .5
        grip_weights = weights * np.exp(-.5 * ((x - .048) / .042) ** 2)
        grip_weights /= sum(grip_weights)
        # An ideal smooth face beams very narrowly around acoustic coincidence.
        # An end, shoulder or guard interrupts that surface. Use finite patches
        # of uncovered moving area at those discontinuities as a second path
        # from the SAME modal velocities to the microphone. No pitch or envelope
        # is shared between objects. These areas are acoustic approximations.
        if blade:
            stations = np.array((.075, .16, .89, .96))
            areas = W * W * np.array((1.65, .88, .67, .31))
        else:
            stations = np.array((.015, .070, .925, .985))
            areas = W * W * np.array((.74, .39, .39, .74))
        widths = np.minimum(.08, (.35*W/L) * np.array((1., .85, .85, 1.)))
        edge_windows = np.exp(-.5*((x[None,:]-stations[:,None])/widths[:,None])**2)
        edge_windows *= weights
        edge_windows /= edge_windows.sum(axis=1,keepdims=True)

        def add(freq, profile, modal_mass, cn, ct, aperture, edge, projection,
                support_scale=1., extra_loss=0., mode_class='surface'):
            if not (10. < freq < limit):
                return
            k = 2 * math.pi * freq / 343.
            kr = k * edge
            efficiency = kr / math.sqrt(1 + kr * kr)
            air_r = 1.205 / (4. * math.pi)
            if mode_class == 'end':
                # End faces radiate outwards in opposing directions.
                patches = air_r * projection * efficiency * np.array(
                    [-A[0] * profile[0], A[-1] * profile[-1]])
            elif mode_class == 'bore':
                patches = air_r * efficiency * aperture * np.array(
                    [-profile[0], profile[-1]])
            else:
                surface = aperture * L * profile
                # Integrate the phase across each rectangular radiating face.
                # A bending face has a uniform transverse velocity. A twisting
                # face has an antisymmetric linear velocity; its first spatial
                # moment is i*(sin(u)-u*cos(u))/u² instead of sinc(u).
                if rect and mode_class in ('broad bend', 'edge bend', 'twist'):
                    transverse = lateral_ray if mode_class != 'edge bend' else face_ray
                    span = w if mode_class != 'edge bend' else h
                    u = .5 * k * transverse * span
                    if mode_class == 'twist':
                        first = np.empty_like(u)
                        small = np.abs(u) < .01
                        first[small] = u[small] * (1. / 3 - u[small] ** 2 / 30.)
                        a = u[~small]
                        first[~small] = (np.sin(a) - a * np.cos(a)) / a ** 2
                        surface = surface * (1j * first)
                    else:
                        surface = surface * np.sinc(u / math.pi)
                patches = []
                for center, hw in zip((-.25 * L, .25 * L), half_weights):
                    directivity = np.exp(1j * k * sinview * (sx - center))
                    patches.append(air_r * projection * efficiency *
                                   np.sum(surface * hw * directivity))
                if mode_class in ('broad bend', 'edge bend', 'twist', 'shell'):
                    # The broad face still sets radiation at grazing coincidence.
                    # Finite faces at the shoulder and ends have a wider pattern.
                    # Their short spatial apertures attenuate waves that alternate
                    # in sign several times within one patch.
                    ka = k * W
                    end_eff = ka / (math.hypot(.65, ka) *
                                    math.hypot(1., (.59 if rect else .36)*ka))
                    phase = np.exp(1j * k * sinview * L *
                                   (stations - np.array((.25,.25,.75,.75))))
                    factor = {'broad bend': .8, 'edge bend': .46,
                              'twist': .44, 'shell': .7}[mode_class]
                    if shape == 'Pipe':
                        # Ovalisation works around the rim's full circumference.
                        # A translating cylinder presents its projected width.
                        factor *= math.pi if mode_class == 'shell' else .65
                    emitted = (edge_windows @ profile) * areas * phase
                    patches = np.asarray(patches) + air_r * end_eff * factor * np.array(
                        [emitted[0]+emitted[1], emitted[2]+emitted[3]])
            # A distributed grip dissipates energy in proportion to the local
            # squared velocity. A lightly supported stock bar uses a smaller loss.
            contact_drag = (12. if blade else 4.2) * support_scale
            if shape == 'Pipe' and mode_class in ('broad bend','edge bend'):
                contact_drag *= 2.4
            support = contact_drag / (2 * modal_mass) * (grip_weights @ (profile ** 2))
            if blade and mode_class in ('broad bend', 'edge bend'):
                # Bending rotates the section in the hand. A 100 mm grip with
                # distributed linear drag has rotational drag c*span²/12.
                rot_drag = contact_drag * .10 ** 2 / 12.
                slope = np.gradient(profile, L / (len(x) - 1))
                support += rot_drag * (grip_weights @ slope ** 2) / (2 * modal_mass)
            radiation_loss = (1.205 * 343. * np.mean(aperture) * L /
                              max(1.e-6, 2 * self.mass)) * efficiency ** 2
            # Wrist motion and losses in the mounting also absorb the lowest
            # flexural modes, where pure internal metal loss approaches zero.
            support += (6.5 if blade else 4.1)/(1.+(freq/2400.)**2)
            decay = (1.3 + math.pi * freq * alloy.loss + support +
                     radiation_loss + extra_loss)
            decay = min(decay, .4 * 2 * math.pi * freq)
            self._all_modes.append((freq, decay, modal_mass, profile, cn, ct, patches, mode_class))

        for axis, I in enumerate(inertia):
            # Circular sections have a pair of degenerate transverse planes.
            if axis == 0 or rect:
                family = _beam_family(x, weights, A, I, alloy.young, alloy.density,
                                      alloy.poisson, L, hilt_mass, limit)
            freqs, profiles, masses = family
            # Two orthogonal contact directions resolved into bending planes.
            cn, ct = ((.90, -.18), (.40, .02))[axis]
            aperture = (w if axis == 0 else h) if rect else w
            if rect:
                view = face_ray if axis == 0 else lateral_ray
            else:
                view = (.82 * broadside + .10 if axis == 0 else
                        .22 + .47 * abs(sinview))
            mode_class = 'broad bend' if axis == 0 else 'edge bend' 
            for f, profile, modal_mass in zip(freqs, profiles, masses):
                add(f, profile, modal_mass, cn, ct, aperture,
                    float(np.mean(aperture)) * .40, view, mode_class=mode_class)

        # Axial and torsional modes. The torsional coordinate measures edge
        # displacement so the associated generalized mass is J_polar/r_edge².
        polar = inertia[0] + inertia[1]
        if rect:
            ratio = h / w
            J = w * h ** 3 / 3. * (1 - .63 * ratio + .052 * ratio ** 5)
            torsion_c = cs * math.sqrt((weights @ J) / (weights @ polar))
            rad = W / 2.
            torque_width = .36 * W
        else:
            torsion_c, rad, torque_width = cs, W / 2., .035 * W
        for n in range(1, min(36, int(2 * L * limit / min(c, torsion_c))) + 1):
            p = np.cos(n * math.pi * x)
            add(n * c / (2 * L), p, shaft_mass / 2, .17, .98, w,
                W / 2, .20 + .65 * abs(sinview), mode_class='end')
            # Opposing sides of a twisting rectangular face radiate with
            # opposite signs. Circular stock has little normal surface motion.
            f = n * torsion_c / (2 * L)
            kt = 2 * math.pi * f * torque_width / 343.
            twist_eff = kt / math.sqrt(1 + kt ** 2)
            twist_mass = alloy.density * L * (weights @ (polar * p ** 2)) / rad ** 2
            view = face_ray if rect else .42 * twist_eff * broadside
            add(f, p, twist_mass, .48, .22, .36 * w, torque_width,
                view, support_scale=.44, mode_class='twist')

        if blade:
            # A blade alone misses the transverse ringing of its guard.
            # Give each arm two cantilever bending directions. Their motion
            # reaches a point on the blade through its driving-point mobility
            # at the shoulder. This is a weak-coupling approximation: the
            # shaft eigenvectors and the hilt's static mass are retained.
            shaft_modes = [row for row in self._all_modes if row[7] in
                           ('broad bend','edge bend','twist')]
            natural = np.array([mode[0] for mode in shaft_modes])
            modal_mass = np.array([mode[2] for mode in shaft_modes])
            distributed = np.array([mode[3] for mode in shaft_modes])
            shoulder = distributed[:, int(.09*(len(x)-1))]
            thick = 1.3*H
            arm_width = min(.43*W, .60*hilt_mass/(alloy.density*thick*3.8*W))
            for arm in (1.72*W, 2.08*W):
                mass = .25 * alloy.density * thick * arm_width * arm
                for depth, aperture, direction in ((thick, arm_width, .9),
                                                   (arm_width, thick, .5)):
                    for root, moment in ((1.8751,.39),(4.6941,.22)):
                        f = root**2 * c * depth / (2.*math.pi*math.sqrt(12.)*arm**2)
                        if not 30. < f < limit:
                            continue
                        # A finite mount impedance limits the motion at the
                        # junction. A center close to a shaft resonance shares
                        # more spatial structure with the vibrating blade.
                        stiffness = (natural/f)**2 - 1.
                        participation = ((moment*mass/modal_mass)*shoulder *
                                         stiffness/(stiffness**2 + .10**2))
                        coupled = participation @ distributed
                        scale = max(1., np.max(np.abs(coupled))/.48)
                        profile = coupled/scale
                        k = 2.*math.pi*f/343.
                        aperture_eff = k*aperture / math.hypot(.52,k*aperture)
                        patch = (1.205/(4.*math.pi) * aperture_eff * arm*aperture *
                                 moment * direction * np.exp(-1j*k*sinview*.16*L))
                        loss = 7.5 + math.pi*f*(alloy.loss + .0018)
                        self._all_modes.append((f,loss,mass,profile,.92,.33,
                                                [patch,0j],'guard'))

        if shape == 'Pipe':
            # Coupled circumferential/axial shell bending families.
            r = .5 * (W - H)
            shell_c = c * H / math.sqrt(12 * (1 - alloy.poisson ** 2))
            for ring in range(2, 12):
                for axial in range(36):
                    kx = axial * math.pi / L
                    kc2 = (ring ** 2 - 1.) / r ** 2
                    k2 = kx*kx + (ring/r)**2
                    bending = shell_c * (kx*kx + kc2)
                    membrane = c/r * kx*kx/k2
                    f = math.hypot(bending, membrane) / (2*math.pi *
                                                          math.sqrt(1 + 1/ring ** 2))
                    if f >= limit:
                        break
                    p = np.cos(axial * math.pi * x)
                    mass = shaft_mass * (.5 if axial == 0 else .25) * (1 + 1/ring**2)
                    # Multipole cancellation at small kr grows with ring order.
                    ka = 2 * math.pi * f * r / 343.
                    proj = (.42 / math.sqrt(ring) * (ka / math.hypot(ka, ring)) ** (ring - 1))
                    add(f, p, mass, .49, .13, w, r, proj, .65, 2.5 + .0007 * f,
                        mode_class='shell')
            # Weak pressure coupling to an open air column. Wall motion drives
            # the air only slightly; its end velocities radiate from the mouths.
            inside = W - 2 * H
            mouth = math.pi * inside ** 2 / 4.
            air_mass = 1.205 * mouth * L / 2.
            for n in range(1, 4):
                f = n * 343. / (2 * (L + .61 * inside))
                p = np.cos(math.pi * n * x)
                add(f, p, air_mass, .00025, .00008, mouth, inside / 2., 1.,
                    support_scale=0., extra_loss=18., mode_class='bore')
        self._pack_modes()
        # The beam families resolve motion along the length. A local 2-D
        # mobility accounts for short cross-sectional surface waves near a
        # contact. v/F = 1/(8 sqrt(D m_a)) is the infinite thin-plate result.
        # The coherent patch area rolls off with frequency as bending-wave
        # wavelength squared. Atmospheric radiation is proportional to dQ/dt.
        wall = float(np.mean(h)) if rect or shape == 'Pipe' else .45 * W
        D = alloy.young * wall ** 3 / (12 * (1 - alloy.poisson ** 2))
        surface_mass = alloy.density * wall
        mobility = 1. / (8 * math.sqrt(D * surface_mass))
        bend_wave = math.sqrt(D / surface_mass)
        aperture = float(np.mean(w))
        # Finite transverse span sets the crossover into local patch motion.
        # The solid-bar estimate treats an outer thickness as an effective plate.
        fc = min(.35 * sr, max(900., .65 * math.pi * bend_wave / aperture ** 2))
        wh = 2 * math.pi * fc
        wc = 2 * math.pi * min(14500., .40 * sr)
        coefficient = 1.205 / (4 * math.pi) * mobility * bend_wave * broadside
        self._local_scale = coefficient * (1. if blade or shape == 'Pipe' else .55)
        # HP(s)=s/(s+wh), LP(s)=wc/(s+wc). Exact sample averages of
        # their continuous-time response to a unit rectangular force pulse.
        count = max(8, int(math.ceil(11. * sr / min(wh, wc))))
        tt = np.arange(count + 1, dtype=float) / sr
        if abs(wc - wh) < .0001 * wc:
            step_int = (1 - np.exp(-wh * tt) * (1 + wh * tt)) / wh
        else:
            step_int = wc / (wc - wh) * (
                -np.expm1(-wh * tt) / wh + np.expm1(-wc * tt) / wc)
        step_avg = np.diff(step_int) * sr
        self._local_ir = np.diff(np.r_[0., step_avg])
        self._local_ir[-1] -= np.sum(self._local_ir)
        self._local_tail = np.zeros((count-1, 2), float)
        self.local_crossover_hz = fc

    def _pack_modes(self):
        modes = sorted(self._all_modes, key=lambda m: m[0])
        del self._all_modes
        columns = list(zip(*modes))
        (self.freqs, self.decays, self.modal_masses, self._shape, self._normal,
         self._tangent) = [np.asarray(a, float) for a in columns[:6]]
        patches = np.asarray(columns[6], complex)
        self.mode_families = np.asarray(columns[7])
        self._radiation = patches.T.copy()
        self.memory_revision = 0
        self._update_transitions()
        self._z = np.zeros(len(self.freqs), np.complex128)

    def _update_transitions(self):
        self.tau = 1 / self.decays
        w0 = 2 * np.pi * self.freqs
        self._wd = np.sqrt(w0 ** 2 - self.decays ** 2)
        pole = -self.decays + 1j * self._wd
        self._b = np.expm1(pole / self.sample_rate) / pole
        self._factor_v = 1 + 1j * self.decays / self._wd
        # The output is sample-average acceleration: Δvelocity / Δtime.
        self._free_accel = self._factor_v * np.expm1(pole / self.sample_rate) * self.sample_rate
        self._powers = np.exp((pole / self.sample_rate)[:, None] *
                              np.arange(self.block + 1)).astype(np.complex64)
        self._readout = self._radiation * self._free_accel

    def retune(self, freqs, decays):
        """Change the rest configuration at a contact boundary without a phase reset."""
        q, v = self.q, self.v
        self.freqs = np.asarray(freqs, float).copy()
        self.decays = np.asarray(decays, float).copy()
        self._update_transitions()
        self._z = v + (self.decays + 1j * self._wd) * q
        self.memory_revision += 1

    @property
    def q(self):
        return self._z.imag / self._wd

    @property
    def v(self):
        return self._z.real - self.decays * self.q

    def port(self, position):
        return StructuralPort(self, position)

    def _kernel(self, port, name):
        """Force → patch pressure Green's function for one block of forcing."""
        if getattr(port, '_revision', -1) != self.memory_revision:
            port._kernels.clear()
            port._revision = self.memory_revision
        if name not in port._kernels:
            drive = getattr(port, name) * self._b / self.modal_masses
            ir = np.empty((2, self.block), float)
            ir[:, 0] = (self._radiation @ (self.sample_rate * self._factor_v * drive)).real
            for c in range(2):
                ir[c, 1:] = np.einsum('i,ij->j', self._readout[c] * drive,
                                      self._powers[:, :self.block - 1]).real
            port._kernels[name] = ir, drive
        return port._kernels[name]

    def render(self, frames, drives=()):
        """Advance state. Drives are (port, normal newtons, tangential newtons).

        Either force can be a scalar or a 1-D array with one value per sample;
        each force is held constant for that sample interval.
        """
        frames = int(frames)
        if frames < 0:
            raise ValueError('Expected a nonnegative frame count')
        drive_inputs = []
        for port, normal, tangent in drives:
            if port.body is not self:
                raise ValueError('The drive port belongs to a different body')
            for name, force in (('normal', normal), ('tangent', tangent)):
                values = np.asarray(force, dtype=float)
                if values.ndim == 0:
                    if values == 0:
                        continue
                    values = np.broadcast_to(values, (frames,))
                if values.shape != (frames,):
                    raise ValueError('One force sample per frame is required')
                drive_inputs.append((port, name, values))
        output = np.empty((frames, 2), np.float32)
        for pos in range(0, frames, self.block):
            n = min(self.block, frames - pos)
            basis = self._powers[:, :n]
            cut = output[pos:pos + n]
            for c in range(2):
                cut[:, c] = np.einsum('i,ij->j', self._readout[c] * self._z, basis).real
            self._z *= self._powers[:, n]
            tail_count = min(n, len(self._local_tail))
            cut[:tail_count] += self._local_tail[:tail_count]
            if tail_count < len(self._local_tail):
                self._local_tail[:-tail_count] = self._local_tail[tail_count:]
            self._local_tail[-tail_count:] = 0.
            for port, name, values in drive_inputs:
                f = values[pos:pos+n]
                active = np.flatnonzero(f)
                if not len(active):
                    continue
                first, end = active[0], active[-1] + 1
                # Restrict work to the actual subinterval of a short contact.
                u = f[first:end]
                # The patch field radiates mainly from the nearer half while
                # keeping pressure continuous as a contact crosses the midpoint.
                weight = min(1., max(0., 2 * port.position - .5))
                split = np.array([1 - weight, weight]) * self._local_scale
                if name == 'tangent':
                    split *= .17
                local = np.convolve(u, self._local_ir)[:, None] * split
                present = min(len(local), n - first)
                cut[first:first + present] += local[:present]
                self._local_tail[:len(local)-present] += local[present:]
                ir, drive = self._kernel(port, name)
                for c in range(2):
                    cut[first:, c] += np.convolve(u, ir[c, :n-first])[:n-first]
                # Exact step response to all impulses up to the block boundary.
                self._z += drive * np.einsum('ij,j->i',
                    self._powers[:, n-end:n-first], u[::-1])
        return output


def make_structure(material, shape, length_m, size=1., sample_rate=32000, view_angle=.34):
    return StructuralBody(material, shape, length_m, size, sample_rate, view_angle)



ListeningScene = namedtuple('ListeningScene', 'room distance yaw')
DEFAULT_SCENE = ListeningScene('Studio', 1.1, 5.)
SOUND_SPEED = 343.2
# Dimensions (m), low- and high-frequency pressure reflection coefficients.
# These coefficients describe illustrative surfaces, not a surveyed room.
ROOMS = {'Open air': None,
         'Studio': ((6.2, 9.4, 2.9), (.68, .45, .74), (.38, .18, .50)),
         'Hall': ((10.8, 15.8, 5.2), (.85, .83, .80), (.64, .61, .54))}


def air_loss_db_m(frequencies):
    """ISO 9613-1 atmospheric absorption at 20 °C, 50% RH, 1 atm."""
    f2 = np.square(frequencies)
    kelvin = 293.15
    water = 50. * 10.**(-6.8346 * (273.16 / kelvin)**1.261 + 4.6151)
    oxygen = 24. + 4.04e4 * water * (.02 + water) / (.391 + water)
    nitrogen = 9. + 280. * water
    relax = (.01275 * math.exp(-2239.1 / kelvin) / (oxygen + f2 / oxygen)
             + .1068 * math.exp(-3352. / kelvin) / (nitrogen + f2 / nitrogen))
    return 8.686 * f2 * (1.84e-11 + relax)


def _causal_path_filter(gain):
    """Minimum-phase impulse response from a smooth positive magnitude curve."""
    n = 2 * (len(gain) - 1)
    cepstrum = np.fft.irfft(np.log(np.maximum(1e-12, gain)), n)
    cepstrum[1:n//2] *= 2
    cepstrum[n//2 + 1:] = 0
    return np.fft.irfft(np.exp(np.fft.rfft(cepstrum)), n)[:48]


class AcousticPath:
    """Four body patches and one contact center, image paths to two ears.

    The dry path uses source pressure at 1 m, spherical spreading, air
    absorption and a frequency-dependent head shadow. The room contributes
    specular images through third order. Its impulse responses are computed
    from geometry. No measured impulse response or other audio is read.
    """

    def __init__(self, bodies, sample_rate, scene=DEFAULT_SCENE):
        self.rate = int(sample_rate)
        if scene.room not in ROOMS or not (.5 <= scene.distance <= 6):
            raise ValueError('Use a listed room and a listener distance of 0.5 to 6 m')
        model = ROOMS[scene.room]
        dims = np.array(model[0] if model else (6.2, 9.4, 2.9))
        source = np.array([dims[0] * .43, 1.65, 1.33])
        head = source + (0., float(scene.distance), .12)
        yaw = math.radians(scene.yaw)
        right = np.array((math.cos(yaw), math.sin(yaw), 0.))
        ears = [head + sign * .0875 * right for sign in (-1., 1.)]
        # Fixed mean poses about the clash. The radiation estimate uses the
        # two half-body patch centroids; large pose changes are outside it.
        forward = head - source
        forward /= np.linalg.norm(forward)
        up = np.array((0., -forward[2], forward[1]))
        lateral = np.array((1., 0., 0.))
        patches = []
        for i, (body, roll) in enumerate(zip(bodies, (.32, -.43))):
            tilt = getattr(body, 'view_angle', (1.02, -.97)[i])
            axis = (math.sin(tilt) * forward + math.cos(tilt) *
                    (math.cos(roll) * lateral + math.sin(roll) * up))
            for x in (.25, .75):
                patches.append(source + axis * body.length * (x - .58))
        # Local compression is a single event at the intersection. Giving its
        # leading wavefront one path avoids comb filtering it between the
        # separated radiating halves of the two objects.
        patches.append(source)
        freq = np.fft.rfftfreq(128, 1. / self.rate)
        loss = air_loss_db_m(freq)
        wall_blend = freq**2 / (freq**2 + 2200.**2)
        if model:
            walls = [lo * (1. - wall_blend) + hi * wall_blend
                     for lo, hi in zip(model[1], model[2])]
            indices = [idx for idx in product(range(-3, 4), repeat=3)
                       if sum(abs(i) for i in idx) <= 3]
        else:
            walls = []
            indices = [(0, 0, 0)]
        paths = []
        for source_i, patch in enumerate(patches):
            for idx in indices:
                # In each dimension images alternate mirror orientation.
                image = np.array([k*d + (d-p if k % 2 else p)
                                  for k, d, p in zip(idx, dims, patch)])
                reflect = np.ones_like(freq)
                for k, wall in zip(idx, walls):
                    reflect *= wall ** abs(k)
                for ear_i, ear in enumerate(ears):
                    direction = image - ear
                    dist = float(np.linalg.norm(direction))
                    ear_axis = right if ear_i else -right
                    far = max(0., -float(np.dot(direction, ear_axis)) / dist)
                    shadow = 1. / np.sqrt(1. + far**2 * (freq / 1850.)**2)
                    spectrum = reflect * shadow * 10.**(-loss * dist / 20.) / dist
                    impulse = _causal_path_filter(spectrum)
                    delay = dist * self.rate / SOUND_SPEED
                    integer = int(math.floor(delay))
                    frac = delay - integer
                    # Causal first-order Thiran allpass. Preserve the bright
                    # attack of fractional paths, including the far ear.
                    if frac > 1e-8:
                        ap = (1. - frac) / (1. + frac)
                        frac_ir = np.r_[ap, (1. - ap * ap) * (-ap)**np.arange(96)]
                        frac_ir /= np.sum(frac_ir)
                        impulse = np.convolve(impulse, frac_ir)
                    paths.append((source_i, ear_i, integer, impulse))
        size = max(index + len(h) for _, _, index, h in paths)
        kernel = np.zeros((len(patches), 2, size), dtype=np.float64)
        for i, e, index, h in paths:
            kernel[i, e, index:index + len(h)] += h
        self.kernel = kernel
        self.duration = size / self.rate
        self.hist = np.zeros((size - 1, 2))
        self.spectra = {}

    def render(self, source):
        """Overlap-add for arbitrary block sizes, with the tail held across hits."""
        frames = len(source)
        n = frames + self.kernel.shape[-1] - 1
        fft_len = 1 << (n - 1).bit_length()
        if fft_len not in self.spectra:
            self.spectra[fft_len] = np.fft.rfft(self.kernel, fft_len, axis=2)
        src = np.fft.rfft(source.T, fft_len, axis=1)
        ears = np.einsum('if,ief->ef', src, self.spectra[fft_len])
        pressure = np.fft.irfft(ears, fft_len, axis=1)[:, :n].T
        pressure[:len(self.hist)] += self.hist
        self.hist[:] = pressure[frames:]
        return pressure[:frames]



def _clash_band(rate, lo, hi, order=3):
    """Causal minimum-phase broad-band FIR, with a soft Nyquist cut."""
    n = 1 << int(math.ceil(math.log(max(64., .005 * rate, 6. * rate / lo), 2)))
    f = np.fft.rfftfreq(n, 1. / rate)
    safe = np.maximum(1., f)
    level = -.5 * (np.log1p((lo/safe)**4) + np.log1p((f/hi)**(2*order)))
    level -= .5 * np.log1p((f / (.425 * rate))**16)
    # Keep the zero-frequency bin smooth on this finite cepstral grid.
    level[0] = level[1] - 2. * math.log(2.)
    c = np.fft.irfft(level, n)
    c[1:n//2] *= 2.
    c[n//2+1:] = 0.
    kernel = np.fft.irfft(np.exp(np.fft.rfft(c)), n)[:n//2]
    kernel *= np.cos(np.linspace(0., math.pi/2., len(kernel)))**2
    # Static pressure is not acoustic radiation. Enforce a zero DC sum
    # after truncation using a smooth correction, not a final impulse.
    window = np.hanning(len(kernel))
    kernel -= window * (kernel.sum() / window.sum())
    return kernel / max(1.e-12, np.linalg.norm(kernel))



class StereoCeiling:
    """Stereo-linked listening dynamics with separate peak and RMS detectors.

    The fast peak detector catches a short compression front. A slower RMS
    detector controls sustained loud ringing, so the first sharp crest does
    not turn down the whole body of a hit. All takes share one input gain.
    """

    def __init__(self, rate):
        self.rate = rate
        self.delay = max(1, int(round(.001 * rate)))
        self.window = max(2, int(round(.007 * rate)))
        self.audio = np.zeros((self.delay, 2))
        self.history = np.zeros(self.delay)
        self.power_history = np.zeros(self.window - 1)
        self.peak_reduction = self.body_reduction = 0.

    def _release(self, target, previous, db_per_second):
        ramp = (db_per_second / self.rate) * np.arange(1, len(target) + 1)
        return np.maximum.accumulate(np.maximum(previous, target + ramp)) - ramp

    def process(self, signal):
        if not len(signal):
            return signal
        peak = np.maximum(np.max(np.abs(signal), axis=1), 1e-12)
        peak_target = np.maximum(0., 20. * np.log10(peak / .82))
        fast = self._release(peak_target, self.peak_reduction, 380.)
        self.peak_reduction = float(fast[-1])
        power = np.concatenate((self.power_history, np.mean(signal * signal, axis=1)))
        self.power_history = power[-(self.window - 1):].copy()
        total = np.r_[0., np.cumsum(power)]
        mean = (total[self.window:] - total[:-self.window]) / self.window
        rms_db = 10. * np.log10(np.maximum(mean, 1e-20))
        body_target = .7 * np.maximum(0., rms_db + 15.5)
        slow = self._release(body_target, self.body_reduction, 65.)
        self.body_reduction = float(slow[-1])
        env = np.maximum(fast, slow)
        joined = np.concatenate((self.history, env))
        self.history = joined[-self.delay:].copy()
        integral = np.r_[0., np.cumsum(joined)]
        width = self.delay + 1
        smoothed = (integral[width:] - integral[:-width]) / width
        delayed = np.concatenate((self.audio, signal), axis=0)
        self.audio = delayed[-self.delay:].copy()
        return delayed[:len(signal)] * np.exp((-math.log(10.) / 20.) * smoothed[:, None])



def _ios_pool_factory(objc):
    # The render worker is a Python thread, outside UIKit's autorelease pools.
    pool = getattr(objc, 'autoreleasepool', None)
    if pool is not None:
        return pool
    # These are the runtime functions used by Objective-C @autoreleasepool.
    runtime = ctypes.CDLL(None)
    push = runtime.objc_autoreleasePoolPush
    push.argtypes = []
    push.restype = ctypes.c_void_p
    pop = runtime.objc_autoreleasePoolPop
    pop.argtypes = [ctypes.c_void_p]
    pop.restype = None

    @contextmanager
    def local_pool():
        token = push()
        try:
            yield
        finally:
            pop(token)

    return local_pool


class NativeOutput:
    """A worker-owned stereo PCM queue. Python never runs on the audio thread."""

    def __init__(self, rate, chunk_frames):
        import objc_util as objc
        objc.load_framework('AVFoundation')
        self._objc = objc
        self._pool = _ios_pool_factory(objc)
        self.rate = int(rate)
        self.chunk_frames = int(chunk_frames)
        self._engine = self._player = self._format = None
        self._started = False
        self._submitted = self._played = 0
        self._last_valid = 0.0
        self._buffer_class = objc.ObjCClass('AVAudioPCMBuffer')
        try:
            with self._pool():
                self._engine = objc.ObjCClass('AVAudioEngine').alloc().init()
                self._player = objc.ObjCClass('AVAudioPlayerNode').alloc().init()
                audio_format = objc.ObjCClass('AVAudioFormat')
                self._format = audio_format.alloc().initStandardFormatWithSampleRate_channels_(
                    float(self.rate), 2)
                if not self._format or not self._engine or not self._player:
                    raise RuntimeError('Unable to create iOS audio graph')
                self._engine.attachNode_(self._player)
                self._engine.connect_to_format_(self._player,
                                                 self._engine.mainMixerNode(),
                                                 self._format)
                self._engine.prepare()
        except Exception:
            self.close()
            raise

    def start(self):
        if self._started:
            return
        with self._pool():
            error = ctypes.c_void_p()
            ok = self._engine.startAndReturnError_(ctypes.byref(error))
            if not ok:
                reason = 'Unable to start iOS audio engine'
                if error.value:
                    reason = str(self._objc.ObjCInstance(error.value).localizedDescription())
                raise RuntimeError(reason)
            self._player.play()
            self._started = True
            self._last_valid = time.monotonic()

    def queued_frames(self):
        if self._started:
            with self._pool():
                if not self._engine.isRunning() or not self._player.isPlaying():
                    raise RuntimeError('iOS audio playback was interrupted')
                node_time = self._player.lastRenderTime()
                stamp = self._player.playerTimeForNodeTime_(node_time) if node_time else None
                if stamp and stamp.isSampleTimeValid() and stamp.sampleRate() > 0:
                    played = round(stamp.sampleTime() * self.rate / stamp.sampleRate())
                    if played > self._played:
                        self._played = played
                        self._last_valid = time.monotonic()
                if time.monotonic() - self._last_valid > 1.5:
                    raise RuntimeError('iOS audio playback clock has stopped')
        return max(0, self._submitted - self._played)

    def write(self, pcm):
        pcm = np.asarray(pcm)
        if pcm.ndim != 2 or pcm.shape[1] != 2 or pcm.dtype != np.int16:
            raise ValueError('Expected stereo int16 PCM with shape (frames, 2)')
        frames = pcm.shape[0]
        if not frames:
            return
        planar = np.ascontiguousarray(pcm.T, dtype=np.float32)
        planar *= 1.0 / 32768.0
        with self._pool():
            if self._started and self._submitted <= self._played:
                # Unscheduled time is audible silence. After an underrun the next
                # packet starts at the live playhead, even if a worker was late.
                self.queued_frames()
            buf = self._buffer_class.alloc().initWithPCMFormat_frameCapacity_(
                self._format, frames)
            if not buf:
                raise RuntimeError('Unable to allocate an iOS audio buffer')
            try:
                buf.setFrameLength_(frames)
                address = buf.floatChannelData(restype=ctypes.c_void_p, argtypes=[])
                if not address:
                    raise RuntimeError('iOS audio buffer has no float channel storage')
                channels = ctypes.cast(address, ctypes.POINTER(ctypes.c_void_p))
                for channel in range(2):
                    ctypes.memmove(channels[channel], planar[channel].ctypes.data,
                                   planar[channel].nbytes)
                self._player.scheduleBuffer_completionHandler_(buf, None)
            finally:
                # scheduleBuffer retains the PCMBuffer until the node consumes it.
                buf.release()
        self._submitted = max(self._submitted, self._played) + frames

    def close(self):
        self._started = False
        with self._pool():
            try:
                if self._player:
                    self._player.stop()
            finally:
                try:
                    if self._engine:
                        self._engine.stop()
                finally:
                    for owned in (self._engine, self._player, self._format):
                        if owned:
                            owned.release()
                    self._engine = self._player = self._format = None
                    self._submitted = self._played = 0




class FIR:
    def __init__(self,h):
        self.h=np.asarray(h); self.tail=np.zeros(len(h)-1)
    def run(self,x):
        y=np.convolve(x,self.h); n=len(x); y[:len(self.tail)]+=self.tail
        self.tail=y[n:].copy(); return y[:n]


# ---------------------------------------------------------------------------
# TRACTION: two viscoelastic shear patches, with adhesion and a moving steel
# surface. All quantities in the contact integrator use SI units.
# ---------------------------------------------------------------------------
RATE=48000
BLOCK=512
Rubber=namedtuple('Rubber','G density mus muk relaxation1 relaxation2 mass_scale')
RUBBERS={
    'Soft gum': Rubber(.34e6,940.,1.23,.57,.0018,.038,1.0),
    'Tire': Rubber(.85e6,1140.,1.06,.48,.0011,.022,1.15),
    'Silicone': Rubber(.20e6,1090.,1.39,.68,.0032,.065,.92),
    'Hard rubber': Rubber(2.4e6,1190.,.83,.39,.00065,.014,1.35),
}
# shape, length in m, section scale relative to SHAPES
STEELS={
    'Ribbon': ('Blade',.48,.82),
    'Tube': ('Pipe',.87,1.42),
    'Slab': ('2×4 bar',.54,.47),
    'Rod': ('Rod',.65,.92),
}
DEFAULT=dict(compression=.24,speed=.22,adhesion=.86,roughness=.31,
             radius=6.5,thickness=8.,motion=0.,rate=2.,tilt=.18,
             volume=.72,contact=0.,ring=.62)
# Motion adds a bipolar *compression* drive. Negative compression separates
# the surfaces. Speed is relative backing travel, not an audio playback rate.
PRESETS={
    'Grip': dict(compression=.27,speed=.11,adhesion=.96,roughness=.23,
                 radius=8.,thickness=13.,motion=.035,rate=2.1,tilt=.21,ring=.56),
    'Squeal': dict(compression=.17,speed=.68,adhesion=.93,roughness=.12,
                   radius=5.,thickness=4.,motion=.012,rate=4.,tilt=.12,ring=.72),
    'Chatter': dict(compression=.15,speed=1.5,adhesion=.78,roughness=.65,
                    radius=7.5,thickness=9.,motion=.17,rate=38.,tilt=.33,ring=.48),
    'Rasp': dict(compression=.34,speed=3.5,adhesion=.35,roughness=.85,
                 radius=6.,thickness=6.,motion=.035,rate=91.,tilt=.24,ring=.34),
}

class Patch:
    """Shear of an elastomer attached to a steadily driven backing.

    Equilibrium spring plus two Maxwell arms (generalized Maxwell solid).
    A frictional junction is either stuck to the steel or moves under an
    age-dependent Stribeck law. Junction age recovers at rest, is renewed
    with sliding distance, and resets after separation. The relative sliding
    mass and finite spring energy give each release a duration; no pulses or
    waveform fragments are triggered. State persists between render blocks.
    """
    def __init__(self):
        self.e=self.b=self.c=self.u=0.
        self.age=0.; self.stuck=True; self.had=False

    def run(self,drive,normal,k,m,adh,rough,steel_rough, rubber,neighbor):
        dt=1./RATE
        e,b,c,u,age,stuck,had=self.e,self.b,self.c,self.u,self.age,self.stuck,self.had
        a1=math.exp(-dt/rubber.relaxation1); a2=math.exp(-dt/rubber.relaxation2)
        age_recover=1-math.exp(-dt/.0037)
        forces=[]; velocities=[]; locked=[]; powers=[]; extensions=[]
        # The hardening coefficient approximates finite-strain shear.
        # k, m vary slowly with geometry and normal compression.
        append=forces.append; apv=velocities.append; apl=locked.append; app=powers.append; ape=extensions.append
        for V,N,K,M,A,R,S,C in zip(drive,normal,k,m,adh,rough,steel_rough,neighbor):
            if N<.005:
                # No traction across an open interface. Internal strain relaxes.
                e*=.991; b*=a1; c*=a2; u=V; age=0.; stuck=False; had=False
                append(0.); apv(0.); apl(0.); app(0.); ape(e); continue
            if not had:
                u=0.; age=.18; stuck=True; had=True
            # Normal pressure increases the actual junction area. The steel
            # height profile changes friction locally as the backing travels.
            muk=rubber.muk*(1.+.22*R*S)
            mus=muk+(rubber.mus-rubber.muk)*A*(.22+.78*age)*(1.+.28*R*S)
            Fs=max(.04,mus*N)
            # Trial viscoelastic update with old slip velocity.
            de=dt*(V-u)
            e+=de; b=a1*b+de*.5*(1+a1); c=a2*c+de*.5*(1+a2)
            # Finite-strain stiffening is bounded to keep the lumped model
            # well conditioned beyond the small-deformation regime.
            hard=1.+min(2.4, 14500.*e*e)
            traction=K*(e*hard+.52*b+.29*c)+.055*math.sqrt(K*M)*(V-u)+.11*K*(e-C)
            if stuck and abs(traction)<=Fs:
                f=traction; u=0.; age+=(1.-age)*age_recover
            else:
                # Adhesion breaks; kinetic friction weakens with speed. A
                # small viscous strengthening at high speed restores stability.
                direction=1. if (u>1e-6 or (abs(u)<=1e-6 and traction>=0.)) else -1.
                slip=abs(u)
                fk=N*(muk+(mus-muk)/(1.+(slip/(.045+.075*(1.-A)))**2)
                      +.025*min(slip,12.))
                if stuck: fk=N*(muk+.25*(mus-muk)); stuck=False
                # Velocity update, friction cannot numerically reverse slip
                # in one step. If the elastic load is below static strength,
                # capture the contact instead (complementarity condition).
                trial=u+dt*(traction-direction*fk)/M
                if trial*direction<=0. and abs(traction)<=Fs:
                    u=0.; f=traction; stuck=True
                elif trial*direction<=0.:
                    direction=1. if traction>=0. else -1.
                    f=direction*min(fk,.98*abs(traction)); u=dt*(traction-f)/M
                else:
                    f=direction*fk; u=trial
                # Numerical guard only, never reached for the normal presets.
                u=max(-25.,min(25.,u))
                age=max(0.,age/(1.+dt*abs(u)/(.00013+.00016*(1.-A))))
            append(f); apv(u); apl(float(stuck)); app(abs(f*u)); ape(e)
        self.e,self.b,self.c,self.u,self.age,self.stuck,self.had=e,b,c,u,age,stuck,had
        return tuple(np.asarray(x) for x in (forces,velocities,locked,powers,extensions))

class Traction:
    """Live driven contact, structural sound and listener. No source buffer."""
    def __init__(self, rubber='Soft gum', steel='Ribbon', room='Studio', seed=4207):
        self.rubber_name=rubber; self.steel_name=steel; self.rubber=RUBBERS[rubber]
        self.shape,self.length,self.size=STEELS[steel]
        self.body=make_structure('Steel',self.shape,self.length,self.size,RATE,.68)
        self.ports=[self.body.port(.38),self.body.port(.62)]
        self.patches=[Patch(),Patch()]
        # An extra compliant rubber backing shares the two local shear loads.
        self.neighbor=[0.,0.]; self.vmetal=0.
        self.params=DEFAULT.copy(); self.phase=0.; self.travel=0.; self.rng=np.random.RandomState(seed)
        self.last_slip=np.zeros(2); self.last_force=np.zeros(2)
        self.last_normal=0.; self.ceiling=StereoCeiling(RATE)
        self.direct=[FIR(_clash_band(RATE,75.,2500.)),FIR(_clash_band(RATE,700.,10500.))]
        self.grain=FIR(_clash_band(RATE,2300.,12300.))
        self.rubber_radiation=FIR(_clash_band(RATE,115.,3800.))
        # The original propagation engine expects two bodies and a common
        # contact source. The short dummy defines only the spatial locations
        # of the two rubber patches; its structural sound is calculated here.
        rubber_pose=namedtuple('RubberPose','length view_angle')(.10,-.64)
        self.ears=AcousticPath([self.body,rubber_pose],RATE,ListeningScene(room,.70,12.))
        self.metrics=dict(load=0.,slip=0.,stick=0.,peak=0.,mass=self.body.mass)
        # Spatially varying asperities: deterministic surface topography, not
        # an audio oscillator. These phases follow accumulated travel in m.
        self.wavelengths=np.array([.017,.0057,.0019,.00063,.00021])
        self.surface_phase=self.rng.uniform(0.,2*np.pi,(2,len(self.wavelengths)))

    def render(self,n,controls):
        # Parameters ramp in real audio time, including pressure and gate.
        p={key:np.linspace(self.params[key],float(controls.get(key,self.params[key])),n+1)[1:] for key in DEFAULT}
        self.params={k:float(x[-1]) for k,x in p.items()}
        phase=self.phase+np.cumsum(p['rate']/RATE); self.phase=float(phase[-1]%1.)
        # Compression is externally imposed by the player; the steel moves
        # relative to the pad. Unlike a frozen passive contact this actuator
        # continuously supplies energy through its tangential motion.
        eps=p['compression']+p['motion']*np.sin(2*np.pi*phase)
        travel=self.travel+np.cumsum(p['speed']/RATE); self.travel=float(travel[-1])
        G=self.rubber.G; area=np.pi*(p['radius']*.001)**2
        h=p['thickness']*.001
        forces=[]; normals=[]; slips=[]; sticks=[]; powers=[]; strains=[]
        # Feedback from the steel's actual modal port velocity (block-delayed
        # and limited for a stable real-time approximation). The two junctions
        # additionally see the preceding block's mean backing strain.
        metalvel=np.clip(.06*self.vmetal,-.22,.22)
        vdrive=p['speed']-metalvel
        for j,patch in enumerate(self.patches):
            x=travel[:,None]/self.wavelengths[None,:]
            # Short-wavelength topography above the band limit is attenuated.
            spatial_weight=np.minimum(1.,(.34*RATE*self.wavelengths[None,:]/np.maximum(.001,p['speed'][:,None]))**3)
            surface=np.sum(np.sin(2*np.pi*x+self.surface_phase[j])*spatial_weight*np.array([.34,.28,.19,.12,.07]),axis=1)
            local_eps=np.clip(eps+(2*j-1)*p['tilt']*.055+.025*p['roughness']*surface,0.,.55)
            lam=1.-local_eps
            # Incompressible neo-Hookean nominal uniaxial compressive stress:
            # P = G (lambda^-2 - lambda). Area is unloaded patch area.
            # Gate physically unloads the interface, rather than muting audio.
            normal=G*area*.5*(lam**-2-lam)*p['contact']
            # Compressed pad becomes shorter and wider (approximately
            # volume preserving); shear stiffness G A/h scales as lambda^-2.
            k=G*area*.5/(h*lam**2)*(1.+(.08 if j else -.08))
            m=self.rubber.density*area*.5*h*self.rubber.mass_scale*(.80 if j==0 else 1.13)
            # A floor on effective mass keeps the shortest user geometry's
            # contact dynamics below the explicit integrator's stability limit.
            m=np.maximum(m,k/(2*np.pi*4200.)**2)
            q=patch.run(vdrive.tolist(),normal.tolist(),k.tolist(),m.tolist(),p['adhesion'].tolist(),
                        p['roughness'].tolist(),surface.tolist(),self.rubber,[self.neighbor[1-j]]*n)
            f,u,st,power,e=q
            forces.append(f); normals.append(normal); slips.append(u); sticks.append(st); powers.append(power); strains.append(e)
        self.neighbor=[float(np.mean(e[-64:])) for e in strains]
        # Equal and opposite friction forces: the rubber mass receives -F;
        # the steel receives +F at the two contact ports. The steel supports
        # normal load as well. Coupling is asymmetric because steel is rigid
        # relative to the rubber at this scale.
        steel=self.body.render(n,[(port,N,F) for port,N,F in zip(self.ports,normals,forces)])
        try:
            self.vmetal=float(np.mean([port.state()[1][1] for port in self.ports]))
        except (FloatingPointError,ValueError): self.vmetal=0.
        # The air sees time-varying force (dipole radiation) and moving
        # rubber surface (compact patch acceleration). No separate free-
        # running waveform, triggered attack, or source sample is present.
        source=np.zeros((n,5))
        source[:,:2]=steel*p['ring'][:,None]*1.4
        totalN=normals[0]+normals[1]
        sumF=forces[0]+forces[1]
        # Force differences launch short stress pulses; the direct response
        # is a broadband minimum-phase approximation of local radiation.
        df=np.diff(np.r_[sum(self.last_force),sumF]); dn=np.diff(np.r_[self.last_normal,totalN])
        self.last_normal=float(totalN[-1]); self.last_force=np.array([f[-1] for f in forces])
        source[:,4]=.048*self.direct[0].run(sumF+.21*totalN)+.13*self.direct[1].run(df+.47*dn)
        # Roughness noise is proportional to dissipated sliding power (zero
        # at stick and separation). It approximates unresolved asperity
        # junctions, not a recording or an unrelated audio noise oscillator.
        power=powers[0]+powers[1]
        source[:,4]+=.027*self.grain.run(self.rng.standard_normal(n)*np.sqrt(np.maximum(0.,power))*p['roughness'])
        # A rubber face has no long metallic ring: strongly damped acoustic
        # radiation from acceleration of its shear patches.
        accel=[]
        for j,u in enumerate(slips):
            du=np.diff(np.r_[self.last_slip[j],u]); self.last_slip[j]=u[-1]
            accel.append(du)
        soft=self.rubber_radiation.run(accel[0]+accel[1])
        source[:,2]=.21*soft+.055*accel[0]; source[:,3]=.21*soft+.055*accel[1]
        a=self.ears.render(source)*p['volume'][:,None]/1.2
        a=self.ceiling.process(a)
        # Smooth residual limiter catches pathological controls without wrap.
        a=.96*np.tanh(a/.96)
        self.metrics=dict(load=float(np.mean(totalN)),slip=float(np.mean(np.abs(slips))),
                          stick=float(np.mean(sticks)),peak=float(np.max(totalN)),mass=self.body.mass)
        if not np.isfinite(a).all(): raise FloatingPointError('Non-finite audio')
        return np.rint(a*32767).astype('<i2')

# ---------------------------------------------------------------------------
# Demonstration & Pythonista performance surface
# ---------------------------------------------------------------------------
def demo(path):
    """One continuous take; no sound samples and no edit between regimes."""
    e=Traction(); p=DEFAULT.copy(); t0=time.monotonic()
    # One contact pair evolves through slow stick-slip, faster squeal,
    # pressure modulation and release. Interpolate gesture targets rather
    # than edit together independently normalized hits.
    keys=[
        (0., dict(contact=0.,speed=.07,compression=.22,adhesion=.97,roughness=.22,volume=.80,radius=7.,thickness=10.,ring=.62)),
        (.25,dict(contact=1.)),
        (1.3,dict(speed=.13,compression=.29)),
        (2.6,dict(speed=.43,compression=.24,thickness=7.)),
        (3.9,dict(speed=1.5,compression=.18,thickness=4.5,roughness=.20)),
        (4.8,dict(speed=.32,compression=.29,thickness=7.,motion=.10,rate=5.)),
        (6.2,dict(speed=.7,compression=.16,motion=.21,rate=19.,roughness=.38)),
        (7.6,dict(speed=1.9,compression=.15,motion=.22,rate=128.,adhesion=.84,roughness=.54)),
        (8.8,dict(speed=4.2,compression=.31,motion=.045,rate=63.,adhesion=.40,roughness=.90)),
        (9.7,dict(speed=.40,compression=.26,motion=.025,rate=3.,adhesion=.98,roughness=.25)),
        (10.8,dict(speed=.09,compression=.19,motion=0.)),
        (11.4,dict(contact=0.,speed=0.)),
        (12.4,dict(contact=0.)),
    ]
    full=[]; q=p.copy()
    for t,d in keys: q.update(d); full.append((t,q.copy()))
    times=[t for t,_ in full]
    with wave.open(path,'wb') as w:
        w.setparams((2,2,RATE,0,'NONE','not compressed'))
        for start in range(0,int(12.4*RATE),BLOCK):
            n=min(BLOCK,int(12.4*RATE)-start); t=(start+n)/RATE
            i=min(len(full)-2,max(0,int(np.searchsorted(times,t)-1)))
            ta,a=full[i]; tb,b=full[i+1]; s=min(1.,max(0.,(t-ta)/(tb-ta))); s=s*s*(3-2*s)
            p={k:a[k]+(b[k]-a[k])*s for k in DEFAULT}
            w.writeframes(e.render(n,p).tobytes())
    print('Rendered %.2f seconds in %.2f seconds' % (12.4,time.monotonic()-t0))

class Live(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True)
        self.controls=DEFAULT.copy(); self.config=('Soft gum','Ribbon','Studio'); self.stop_event=threading.Event()
        self.status='Starting'; self.metrics={}; self.commands=queue.Queue(); self.recording=False; self.record_path=None
    def run(self):
        out=None; writer=None; config=None; engine=None
        try:
            while not self.stop_event.is_set():
                if config!=self.config:
                    config=self.config; self.status='Building surface'
                    if out: out.close(); out=None
                    engine=Traction(*config); out=NativeOutput(RATE,BLOCK)
                    for _ in range(4): out.write(engine.render(BLOCK,self.controls.copy()))
                    out.start(); self.status='Live'
                while True:
                    try: cmd=self.commands.get_nowait()
                    except queue.Empty: break
                    if cmd=='record' and writer is None:
                        directory=os.path.expanduser('~/Documents'); os.makedirs(directory,exist_ok=True)
                        self.record_path=os.path.join(directory,'Traction-'+time.strftime('%Y%m%d-%H%M%S')+'.wav')
                        writer=wave.open(self.record_path,'wb'); writer.setparams((2,2,RATE,0,'NONE','not compressed')); self.recording=True
                    elif cmd=='finish' and writer is not None:
                        writer.close(); writer=None; self.recording=False
                if out.queued_frames()<BLOCK*4:
                    pcm=engine.render(BLOCK,self.controls.copy()); out.write(pcm); self.metrics=engine.metrics.copy()
                    if writer: writer.writeframesraw(pcm.tobytes())
                else: time.sleep(.002)
        except Exception as exc: self.status='Audio: '+str(exc)
        finally:
            if writer: writer.close()
            self.recording=False
            if out: out.close()


def main():
    import ui
    import dialogs
    ACCENT='#e0f77c'; INK='#e7eae0'; MUTED='#909d94'; BG='#101815'; PANEL='#1b2821'
    class Pad(ui.View):
        def __init__(self,owner):
            super().__init__(); self.owner=owner; self.background_color=PANEL; self.corner_radius=12
        def draw(self):
            w,h=self.width,self.height
            ui.set_color('#34473a')
            for i in range(1,5):
                x=i*w/5; path=ui.Path(); path.move_to(x,0); path.line_to(x,h); path.stroke()
                y=i*h/5; path=ui.Path(); path.move_to(0,y); path.line_to(w,y); path.stroke()
            ui.draw_string('LIGHT CONTACT', (10,8,w-20,18),font=('Menlo',10),color=MUTED)
            ui.draw_string('COMPRESSION', (10,h-24,w-20,18),font=('Menlo',10),color=MUTED)
            ui.draw_string('SLIP VELOCITY  →',(10,h-24,w-20,18),font=('Menlo',10),color=MUTED,alignment=ui.ALIGN_RIGHT)
            c=self.owner.live.controls; x=w*math.log1p(c['speed']/.02)/math.log1p(6./.02)
            y=h*(c['compression']+.05)/.60
            x=max(8,min(w-8,x)); y=max(8,min(h-8,y))
            ui.set_color(ACCENT if c['contact']>.5 else MUTED); ui.Path.oval(x-8,y-8,16,16).fill()
        def move(self,t):
            x=max(0.,min(1.,t.location[0]/max(1,self.width))); y=max(0.,min(1.,t.location[1]/max(1,self.height)))
            self.owner.set_value('speed',.02*math.expm1(x*math.log1p(6./.02)))
            self.owner.set_value('compression',-.05+.60*y)
            self.owner.live.controls['contact']=1.; self.set_needs_display()
        def touch_began(self,t): self.move(t)
        def touch_moved(self,t): self.move(t)
        def touch_ended(self,t):
            if not self.owner.hold: self.owner.live.controls['contact']=0.
            self.set_needs_display()
        def touch_cancelled(self,t): self.touch_ended(t)
    class Instrument(ui.View):
        def __init__(self):
            super().__init__(); self.name='TRACTION'; self.background_color=BG; self.live=Live(); self.hold=False; self.rows={}
            self.titlelabel=ui.Label(text='T R A C T I O N',font=('AvenirNext-DemiBold',27),text_color=ACCENT); self.add_subview(self.titlelabel)
            self.sub=ui.Label(text='Rubber / steel · driven friction',font=('AvenirNext-Regular',14),text_color=MUTED); self.add_subview(self.sub)
            self.status=ui.Label(font=('Menlo',11),text_color=INK,number_of_lines=2); self.add_subview(self.status)
            self.pad=Pad(self); self.add_subview(self.pad)
            self.buttons=[]
            for title,action in [('Hold',self.toggle),('Record',self.record),('Presets',self.preset)]:
                b=ui.Button(title=title,tint_color=ACCENT,background_color=PANEL,corner_radius=8); b.action=action; self.add_subview(b); self.buttons.append(b)
            self.scroll=ui.ScrollView(); self.add_subview(self.scroll); self.selectors=[]
            for i,(name,values) in enumerate([('Soft gum',list(RUBBERS)),('Ribbon',list(STEELS)),('Studio',list(ROOMS))]):
                b=ui.Button(title=name,tint_color=ACCENT,background_color=PANEL,corner_radius=8); b.action=self.choose(i,values); self.scroll.add_subview(b); self.selectors.append(b)
            specs=[('compression','Compression',-.05,.55,False),('speed','Slip drive · m/s',0.,6.,True),('adhesion','Adhesion',0.,1.,False),('roughness','Surface roughness',0.,1.,False),('radius','Pad radius · mm',3.,13.,False),('thickness','Pad thickness · mm',3.,20.,False),('motion','Normal oscillation depth',0.,.55,False),('rate','Normal oscillation · Hz',0.,900.,True),('tilt','Load asymmetry',0.,1.,False),('ring','Steel radiation',0.,1.,False),('volume','Output',0.,1.,False)]
            for key,title,lo,hi,log in specs:
                label=ui.Label(font=('AvenirNext-Medium',15),text_color=INK); slider=ui.Slider(); slider.tint_color=ACCENT
                self.scroll.add_subview(label); self.scroll.add_subview(slider)
                self.rows[key]=(label,slider,title,lo,hi,log)
                def changed(sender,k=key):
                    _,_,_,l,h,g=self.rows[k]; v=l+.02*math.expm1(sender.value*math.log1p((h-l)/.02)) if g else l+(h-l)*sender.value
                    self.set_value(k,v); self.pad.set_needs_display()
                slider.action=changed; self.set_value(key,DEFAULT[key])
            self.live.start(); self.update_interval=.12
        def set_value(self,key,value):
            if key not in self.rows:return
            label,s,title,l,h,g=self.rows[key]; v=max(l,min(h,float(value)))
            self.live.controls[key]=v; s.value=math.log1p((v-l)/.02)/math.log1p((h-l)/.02) if g else (v-l)/(h-l)
            label.text='%s   %.3g'%(title,v)
        def choose(self,i,values):
            def action(sender):
                old=self.live.config[i]; val=dialogs.list_dialog('Choose surface',values)
                if val and val!=old:
                    c=list(self.live.config); c[i]=val; self.live.config=tuple(c); sender.title=val
            return action
        def toggle(self,sender):
            self.hold=not self.hold; self.live.controls['contact']=float(self.hold); sender.title='Release' if self.hold else 'Hold'; self.pad.set_needs_display()
        def record(self,sender):
            self.live.commands.put('finish' if self.live.recording else 'record')
        def preset(self,sender):
            name=dialogs.list_dialog('Contact regime',list(PRESETS))
            if name:
                for k,v in PRESETS[name].items(): self.set_value(k,v)
                self.pad.set_needs_display()
        def layout(self):
            w,h=self.width,self.height; ph=min(205,max(108,h*.25))
            self.titlelabel.frame=(16,8,w-32,36); self.sub.frame=(17,43,w-34,22); self.status.frame=(16,66,w-32,32); self.pad.frame=(14,103,w-28,ph)
            y=110+ph
            for i,b in enumerate(self.buttons): b.frame=(14+i*(w-24)/3,y,(w-42)/3,36)
            self.scroll.frame=(0,y+43,w,max(40,h-y-43))
            for i,b in enumerate(self.selectors): b.frame=(14+i*(w-24)/3,4,(w-42)/3,34)
            for i,(label,s,_,_,_,_) in enumerate(self.rows.values()): label.frame=(18,48+i*63,w-36,24); s.frame=(18,73+i*63,w-36,30)
            self.scroll.content_size=(w,60+len(self.rows)*63)
        def update(self):
            m=self.live.metrics
            self.status.text=('%s   |   %.1f N   %.0f%% stick\n%.2f m/s actual slip   |   %.2f kg steel'%(self.live.status,m.get('load',0),100*m.get('stick',0),m.get('slip',0),m.get('mass',0))) if self.live.status=='Live' else self.live.status
            self.buttons[1].title='Stop rec' if self.live.recording else 'Record'
        def will_close(self): self.live.stop_event.set()
    Instrument().present('fullscreen',hide_title_bar=True)

if __name__=='__main__':
    import sys
    if len(sys.argv)>2 and sys.argv[1]=='--demo': demo(sys.argv[2])
    else: main()