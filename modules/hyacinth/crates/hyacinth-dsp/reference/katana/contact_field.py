# -*- coding: utf-8 -*-
"""Contact Field: continuous driven metal interaction synthesis for Pythonista.
Desktop: python contact_field.py --demo preview.wav
"""

from collections import deque, namedtuple
from collections import namedtuple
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


# Young's modulus (GPa), Poisson ratio, bulk modulus (GPa), volume per atom
# (angstrom^3), effective electrons/site (of 4 states), orbital spacing (eV),
# narrow/broad hopping ratio, exponential repulsion range parameter.
# The Young's modulus and Poisson ratio match the body model used for audio.
# Alloys are spatial averages. There is no explicit alloy chemistry, magnetic
# ordering, grain structure or atomic surface reconstruction in this model.
_EOS_DATA = {
    'Steel':    (200., .29, 166., 11.80, 2.36, .75, .32, 10.4),
    'Aluminum': ( 69., .33,  76., 16.60, 1.26, 1.2, .58,  8.9),
    'Brass':    (103., .34, 108., 12.45, 2.78, .58, .45, 10.7),
    'Bronze':   (110., .34, 112., 12.70, 2.67, .69, .42, 10.8),
    'Copper':   (117., .34, 140., 11.81, 2.90, .47, .40, 11.0),
    'Titanium': (114., .34, 110., 17.65, 1.83, .89, .31,  9.8),
}
_EOS_EV_J = 1.602176634e-19
_EOS_KT_EV = 8.617333262e-5 * 300.


def _electronic_free_energy(strain, filling, split_ev, narrow_ratio):
    """Finite periodic 4×4×4 cell. Returns band Helmholtz energy in eV/site.

    Diagonalize the two-orbital k-space blocks of a nearest-neighbor reference
    lattice, populate eigenstates at fixed electron number, then include the
    electronic entropy. The hopping terms vary with interatomic spacing.
    """
    # This symmetric shifted mesh uses antiperiodic finite-cell boundaries.
    k = 2. * np.pi * (np.arange(4) + .5) / 4.
    cosines = np.cos(k)
    cx, cy, cz = np.meshgrid(cosines, cosines, cosines, indexing='ij')
    structure = (cx + cy + cz).ravel()[None, :]
    mix_shape = (cz - .5 * (cx + cy)).ravel()[None, :]
    spacing = np.cbrt(1. - np.asarray(strain))[:, None]
    # Broad and narrow orbitals have different effective hopping ranges.
    h = np.empty((len(strain), structure.size, 2, 2))
    h[:, :, 0, 0] = -2. * 1.15 * np.exp(-2.35 * (spacing - 1.)) * structure
    h[:, :, 1, 1] = split_ev - 2. * 1.15 * narrow_ratio * np.exp(
        -3.85 * (spacing - 1.)) * structure
    mix = .29 * np.exp(-3.05 * (spacing - 1.)) * mix_shape
    h[:, :, 0, 1] = mix
    h[:, :, 1, 0] = mix
    bands = np.linalg.eigvalsh(h).reshape(len(strain), -1)
    n_sites = structure.size
    low = np.min(bands, axis=1) - 2.
    high = np.max(bands, axis=1) + 2.
    for _ in range(48):
        mu = .5 * (low + high)
        d = np.clip((bands - mu[:, None]) / _EOS_KT_EV, -100., 100.)
        electrons = 2. * np.sum(1. / (1. + np.exp(d)), axis=1) / n_sites
        low = np.where(electrons < filling, mu, low)
        high = np.where(electrons < filling, high, mu)
    mu = .5 * (low + high)
    # Helmholtz F = grand potential + mu*N. logaddexp is stable even for
    # orbitals many thermal energies away from the Fermi level.
    log_z = np.logaddexp(0., (mu[:, None] - bands) / _EOS_KT_EV)
    return mu * filling - 2. * _EOS_KT_EV * np.sum(log_z, axis=1) / n_sites


class _ElectronicMaterial:
    def __init__(self, name):
        young, nu, bulk, volume, fill, split, ratio, q = _EOS_DATA[name]
        self.young = young * 1.e9
        self.poisson = nu
        self.bulk = bulk * 1.e9
        self.volume_m3 = volume * 1.e-30
        self.name = name
        # Include two extra points on either side for fourth-order derivatives.
        step = .00025
        strain = step * np.arange(-2, 83)
        spacing = np.cbrt(1. - strain)
        band = _electronic_free_energy(strain, fill, split, ratio)
        band_slope = (band[0] - 8.*band[1] + 8.*band[3] - band[4]) / (12.*step)
        # F = band + A exp[-q (a/a0 - 1)]. Fix A by zero equilibrium stress.
        rep_ev = -3. * band_slope / q
        if rep_ev <= 0.:
            raise ValueError('Electronic binding did not produce a repulsive core')
        energy_ev = band + rep_ev * np.exp(-q * (spacing - 1.))
        curvature = (-energy_ev[0] + 16.*energy_ev[1] - 30.*energy_ev[2]
                     + 16.*energy_ev[3] - energy_ev[4]) / (12.*step**2)
        # The empirical energy scale enforces K(0)=V*d²F/dV². Since strain
        # = 1 - V/V0, P = (1/V0)*dF/dstrain.  1 eV / Å³ = 160.218 GPa.
        if curvature <= 0.:
            raise ValueError('Unstable electronic equation of state')
        self.energy_scale = self.bulk / (curvature * _EOS_EV_J / self.volume_m3)
        pressure_ev = (energy_ev[:-4] - 8.*energy_ev[1:-3] + 8.*energy_ev[3:-1]
                       - energy_ev[4:]) / (12.*step)
        pressure = self.energy_scale * _EOS_EV_J / self.volume_m3 * pressure_ev
        self.pressure_pa = pressure - pressure[0]
        self.strain = strain[2:-2]
        self.secant = np.ones_like(self.strain)
        self.secant[1:] = self.pressure_pa[1:] / (self.bulk * self.strain[1:])
        if np.any(np.diff(self.pressure_pa) <= 0.) or np.any(np.diff(self.secant) < 0.):
            raise ValueError('Unstable compression table for ' + name)


@lru_cache(maxsize=6)
def _electronic_material(name):
    return _ElectronicMaterial(name)


class _ElectronicPair:
    """Hertz stiffness multiplier vs mean pressure (Pa) under a compressive load.

    Transfer each bulk secant ratio to Young's modulus at fixed Poisson ratio.
    Then combine the two Young's moduli using the Hertz compliance sum. This
    transfer is a hydrostatic proxy for the contact's nonuniform stress state.
    Restrict the correction to the range of the 0–2% volume-compression table.
    """

    def __init__(self, name_a, name_b):
        self.material_a = a = _electronic_material(name_a)
        self.material_b = b = _electronic_material(name_b)
        ca = (1. - a.poisson**2) / a.young
        cb = (1. - b.poisson**2) / b.young
        self.young_effective = 1. / (ca + cb)
        self.max_pressure_pa = max(a.pressure_pa[-1], b.pressure_pa[-1])
        p = np.linspace(0., self.max_pressure_pa, 257)
        fa = np.interp(p, a.pressure_pa, a.secant)
        fb = np.interp(p, b.pressure_pa, b.secant)
        self._factors = (ca + cb) / (ca / fa + cb / fb)
        self._pressure_axis = p
        self._inverse_step = (len(p) - 1) / self.max_pressure_pa

    def factor_scalar(self, mean_pressure_pa):
        """Fast interpolation for one Hertz contact force evaluation."""
        x = mean_pressure_pa * self._inverse_step
        if x <= 0.:
            return 1.
        n = len(self._factors) - 1
        if x >= n:
            return float(self._factors[-1])
        i = int(x)
        y = self._factors
        return float(y[i] + (x - i) * (y[i + 1] - y[i]))

    def factor(self, mean_pressure_pa):
        """Scalar or NumPy array in pascals; returns a dimensionless factor."""
        if np.isscalar(mean_pressure_pa):
            return self.factor_scalar(mean_pressure_pa)
        return np.interp(mean_pressure_pa, self._pressure_axis, self._factors)


@lru_cache(maxsize=36)
def electronic_pair(name_a, name_b):
    """Return a cached pressure correction for two UI material names."""
    return _ElectronicPair(name_a, name_b)


# When this section is bundled, the material and section tables already exist.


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


class MaterialMemory:
    """A spatially averaged unloading model for a percussion voice.

    Dent is surface indentation, curvature is signed residual curvature and
    fatigue is a bounded acoustic loss coordinate. The reference modes form
    a fixed Ritz basis. Changes to their frequencies and losses are projected
    from the altered cross-section. This approximation is intended for sound.
    """
    _points = 65
    _fields = ('dent', 'curvature', 'hardening', 'fatigue')
    # Effective first-yield strain for each acoustic material preset. Actual
    # stock depends strongly on temper, surface treatment and prior loading.
    _flow_strain = {'Steel': .00155, 'Aluminum': .0017, 'Brass': .0014,
                    'Bronze': .0018, 'Copper': .00085, 'Titanium': .0033}

    _thermal = {'Steel': (45., 470.), 'Aluminum': (205., 900.),
                'Brass': (109., 380.), 'Bronze': (60., 390.),
                'Copper': (390., 385.), 'Titanium': (19., 520.)}

    def __init__(self, body):
        self.body = body
        self.x = np.linspace(0., 1., self._points)
        self.dx = body.length / (self._points - 1)
        self.flow = self._flow_strain[body.material]
        conductivity, heat_capacity = self._thermal[body.material]
        self.effusivity = math.sqrt(conductivity * body.density * heat_capacity)
        w = np.full(self._points, body.width)
        h = np.full(self._points, body.depth)
        if body.shape == 'Blade':
            w *= 1. - .26*self.x - .36*self.x**7
            h *= 1. - .38*self.x
        circular = body.shape in ('Pipe', 'Rod')
        if circular:
            outer = w / 2.
            inner = np.zeros_like(w) if body.shape == 'Rod' else outer - h
            inertia = .25*math.pi*(outer**4 - inner**4)
            section_modulus = inertia / outer
            half_edge = outer
            broad_inertia = edge_inertia = inertia
            area = math.pi*(outer**2 - inner**2)
        else:
            outer, half_edge = h/2., w/2.
            section_modulus = w*h**2/6.
            area = w*h
            broad_inertia = area*h*h/12.
            edge_inertia = area*w*w/12.
        self.wall = h.copy() if body.shape != 'Rod' else w/2.
        self.outer = outer
        self.yield_moment = body.young * self.flow * section_modulus
        self._base_freq = body.freqs.copy()
        self._base_decay = body.decays.copy()
        self._base_radiation = body._radiation.copy()
        families = np.asarray(body.mode_families)
        self._flex = (families == 'broad bend') | (families == 'edge bend')
        self._fund = int(np.flatnonzero(self._flex)[0]) if np.any(self._flex) else 0
        self._air = (families == 'bore')
        samples = body._shape.shape[1]
        spacing = body.length / (samples - 1)
        ref_grid = np.linspace(0., 1., samples)
        derivative = np.gradient(body._shape, spacing, axis=1)
        curvature = np.gradient(derivative, spacing, axis=1)
        # Use quadrature samples from the fully resolved modal shape. Taking
        # derivatives *after* resampling would alias high bending modes.
        local_curvature = np.array([np.interp(self.x, ref_grid, row) for row in curvature])
        slope = np.array([np.interp(self.x, ref_grid, row) for row in derivative])
        coeff = local_curvature[self._flex] * np.where(
            (families[self._flex] == 'edge bend')[:, None], half_edge, outer)
        self._strain_sq = coeff**2
        # First-order modal stiffness perturbation uses the *pristine*
        # strain-energy density EI(x)*κ(x)² as its quadrature weight. This
        # distinction matters for a tapered voice. Axial modes use EA(x).
        section_i = np.where((families == 'edge bend')[:, None],
                             edge_inertia, broad_inertia)
        weight = np.where(self._flex[:, None], section_i*local_curvature**2,
                          area*slope**2)
        for i in np.flatnonzero(weight.max(axis=1) == 0):
            weight[i] = 1.
        weight[:, (0, -1)] *= .5
        self._weight = weight / np.maximum(weight.sum(axis=1, keepdims=True), 1e-30)
        self._clear()

    def _clear(self):
        for field in self._fields:
            setattr(self, field, np.zeros(self._points))
        self.plastic_work_j = 0.
        self.heat_j = 0.
        self.bending_work_j = 0.
        self._offset = np.zeros(self._points)
        self._slope = np.zeros(self._points)

    def surface(self, position):
        x = min(1., max(0., float(position)))
        dent, wall, hard, fatigue, offset, slope = [
            float(np.interp(x, self.x, field)) for field in
            (self.dent, self.wall, self.hardening, self.fatigue, self._offset, self._slope)]
        flatten = min(1., dent / max(1.e-9, .12*wall))
        return dict(dent_m=dent, set_m=offset, slope=slope, hardening=hard,
                    fatigue=fatigue, radius_scale=1.+.95*flatten,
                    roughness_scale=1.-.30*flatten+.42*fatigue)

    def _geometry(self):
        # Integral of residual curvature twice. Remove the rigid line joining
        # the ends so the displayed profile is invariant to rigid recoil.
        slope = np.r_[0., np.cumsum(.5*self.dx*(self.curvature[:-1] + self.curvature[1:]))]
        offset = np.r_[0., np.cumsum(.5*self.dx*(slope[:-1] + slope[1:]))]
        self._slope = slope - offset[-1] / self.body.length
        self._offset = offset - self.x * offset[-1]

    def _retune(self):
        self._geometry()
        if not any(np.any(getattr(self, name)) for name in self._fields):
            self.body._radiation = self._base_radiation.copy()
            self.body.retune(self._base_freq, self._base_decay)
            return
        # Elastic unloading stiffness is close to its original value. The
        # leading section correction is geometric (I scales with depth³).
        # A separate saturating compliance and loss model represents local
        # hysteresis and cold-worked regions in this acoustic reduction.
        fraction = self.dent / self.wall
        local_k = (1.-.65*fraction)**3 / (
            1.+.72*self.fatigue+.30*(self.body.length*self.curvature)**2)
        relative_k = np.einsum('ij,j->i', self._weight, local_k)
        softened = np.where(self._flex, 1., .42)
        softened[self._air] = 0.
        freq = self._base_freq * np.sqrt(1. - softened *
                                        (1. - np.clip(relative_k, .35, 1.)))
        local_loss = .010*self.fatigue + .002*self.hardening + .005*fraction
        loss = np.einsum('ij,j->i', self._weight, local_loss)
        decay = self._base_decay + math.pi*freq*loss*softened
        decay = np.minimum(decay, .45*2.*math.pi*freq)
        # A residual curve tips each radiating half. This broadside projection
        # is a first-order change about the nominal observation direction.
        b = self.body
        slope = np.interp((.25,.75), self.x, self._slope)
        ref = max(.32, abs(math.cos(b.view_angle)))
        change = np.cos(b.view_angle + np.arctan(slope)) - math.cos(b.view_angle)
        patch_gain = np.clip(1. + change/ref, .65, 1.45)
        b._radiation = self._base_radiation * patch_gain[:, None]
        b.retune(freq, decay)

    def apply(self, position, sign, trace, share, plastic_budget, heat):
        """Commit an ended contact exactly once, at its sample-clock boundary."""
        self.heat_j += heat
        self.plastic_work_j += plastic_budget
        if not len(trace.normal) or plastic_budget <= 0.:
            return
        b = self.body
        position = min(1., max(0., float(position)))
        # Upper envelope of modal fibre strain after the actual force history,
        # estimated from q/v at release. Broad- and edge-bending planes both
        # contribute. This is a cycle-envelope approximation to section yield.
        amp = np.abs(b._z[self._flex]) / b._wd[self._flex]
        strain = np.sqrt(np.einsum('i,ij->j', amp**2, self._strain_sq))
        flow = self.flow * (1. + self.hardening)
        excess = np.maximum(0., 1.18*strain - flow)
        # Free-body inertial bending moment distribution for a point impulse,
        # including rigid translation and rotation of an equivalent uniform
        # section. It sets the direction of residual curvature along the span.
        x = self.x
        moment = (np.maximum(0., x-position) - .5*x*x
                  - 12.*(position-.5)*(x**3/6.-x*x/4.))
        direction = moment / (np.abs(moment) + .015)
        delta_k = sign * direction * excess / self.outer
        capacity = .50 / b.length
        delta_k = np.clip(self.curvature + delta_k, -capacity, capacity) - self.curvature
        moment_y = self.yield_moment * (1. + self.hardening)
        cost = float(np.sum(moment_y*np.abs(delta_k))*self.dx)
        # Attribute a bounded portion of the same irreversible work to the
        # resolved bend. This avoids charging returned modal energy twice.
        bend_work = min(.65*plastic_budget, cost)
        if cost > 0.:
            delta_k *= bend_work / cost
        self.curvature += delta_k
        self.bending_work_j += bend_work

        surface_budget = max(0., plastic_budget - bend_work)
        local_wall = float(np.interp(position, x, self.wall))
        prior = self.surface(position)
        peak_indent = max(0., float(trace.diagnostics.get('peak_residual_indent_m', 0.)))
        # Persistent depth is accumulated with a saturation and hardening
        # correction. The 1-D fields represent averaged surface patches.
        increment = peak_indent*share*(surface_budget/plastic_budget) / (1.+prior['hardening'])
        width = max(.018, min(.085, (b.width + 6.*increment) / (2.*b.length)))
        patch = np.exp(-.5*((x-position)/width)**2)
        room = np.maximum(0., 1.-self.dent/(.25*self.wall))
        d_depth = np.minimum(increment*patch*room, .25*self.wall - self.dent)
        self.dent += d_depth
        fibre_increment = np.abs(delta_k) * self.outer
        equivalent = .16*d_depth/self.wall + fibre_increment
        self.hardening += (.40-self.hardening) * (-np.expm1(-equivalent/(4.*self.flow)))
        # An acoustic low-cycle loss term, driven only by post-yield strain.
        # Repeated high-strain cycles can broaden resonances before a bend
        # is large. This quantity has no interpretation as fracture risk.
        overstress = np.clip(excess / flow, 0., 5.)
        cycling = .065*overstress**1.6
        # Keep a tiny impulse from claiming wear caused by a previous ring.
        scale = max(1e-9, b.mass*self.flow**2*b.young/b.density)
        participation = min(1., 22.*plastic_budget / scale)
        wear = participation*cycling + .25*d_depth/self.wall
        self.fatigue += (1.-self.fatigue) * (-np.expm1(-wear))
        if np.any(d_depth) or np.any(delta_k) or np.any(wear):
            self._retune()

    def summary(self):
        cents = 1200.*math.log2(self.body.freqs[self._fund] / self._base_freq[self._fund])
        return dict(dent_mm=float(np.max(self.dent)*1000.),
                    bend_mm=float(np.max(np.abs(self._offset))*1000.),
                    bend_profile_mm=(self._offset[::4]*1000.).tolist(),
                    hardening_percent=float(100.*max(self.hardening)),
                    fatigue_percent=float(100.*max(self.fatigue)),
                    heat_j=float(self.heat_j), plastic_work_j=float(self.plastic_work_j),
                    bending_work_j=float(self.bending_work_j), mode_shift_cents=cents)

    def snapshot(self):
        state = {name: getattr(self, name).tolist() for name in self._fields}
        state.update(version=1, plastic_work_j=self.plastic_work_j,
                     bending_work_j=self.bending_work_j, heat_j=self.heat_j)
        return state

    def restore(self, state):
        if not isinstance(state, dict) or state.get('version') != 1:
            raise ValueError('Unsupported material-state snapshot')
        bounds = ((0., .25*self.wall), (-.50/self.body.length, .50/self.body.length),
                  (0., .40), (0., 1.))
        arrays = {}
        for name, (low, high) in zip(self._fields, bounds):
            a = np.asarray(state.get(name), dtype=float)
            if (a.shape != self.x.shape or not np.isfinite(a).all() or
                    np.any(a < np.asarray(low)-1.e-14) or np.any(a > np.asarray(high)+1.e-14)):
                raise ValueError('Invalid material state: ' + name)
            arrays[name] = np.clip(a, low, high).copy()
        numbers = {}
        for name in ('heat_j','plastic_work_j','bending_work_j'):
            value = state.get(name)
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                raise ValueError('Invalid material work history')
            if not math.isfinite(value) or not 0. <= value <= 1.e100:
                raise ValueError('Material work must be finite and nonnegative')
            numbers[name] = float(value)
        if numbers['bending_work_j'] > numbers['plastic_work_j'] + 1.e-10:
            raise ValueError('Inconsistent material work history')
        for name, value in dict(arrays, **numbers).items():
            setattr(self, name, value)
        self._retune()

    def reset(self):
        self._clear()
        self._retune()


def attach_material_memory(body):
    if not hasattr(body, 'memory'):
        body.memory = MaterialMemory(body)
    return body.memory


def apply_contact_memory(a, b, point_a, point_b, trace):
    """Partition each pair loss once and project its material state onto both bodies."""
    ma, mb = attach_material_memory(a), attach_material_memory(b)
    sa, sb = ma.surface(point_a), mb.surface(point_b)
    # Softer surfaces take a larger fraction of indentation. The compliance
    # weights include cold work from earlier hits at these contact positions.
    ca = 1. / (a.young * ma.flow * (1. + sa['hardening']))
    cb = 1. / (b.young * mb.flow * (1. + sb['hardening']))
    share = ca / (ca + cb)
    d = trace.diagnostics
    plastic = max(0., float(d['plastic_work_j']))
    heat = max(0., float(d.get('heat_estimate_j', d['sliding_work_j'] +
                              d['damping_work_j'] + .90*plastic)))
    # Heat and deformation work overlap through plastic dissipation. Heat is
    # a cumulative contact estimate, not an independently added energy sink.
    # Heat from local plastic flow stays in the body that yielded.
    # Contact-interface heat divides by thermal effusivity, as for
    # initially isothermal half-spaces. Neither estimate is a temperature.
    plastic_heat = min(heat, .90*plastic)
    interface_share = ma.effusivity / (ma.effusivity + mb.effusivity)
    heat_a = plastic_heat*share + (heat-plastic_heat)*interface_share
    ma.apply(point_a, 1., trace, share, plastic*share, heat_a)
    mb.apply(point_b,-1., trace, 1.-share, plastic*(1.-share), heat-heat_a)
    return dict(state_a=ma.summary(), state_b=mb.summary())


ContactTrace = namedtuple('ContactTrace', 'normal tangent diagnostics')


def _contact_radius(body):
    # Effective round asperity curvature. The nominal body section doesn't
    # specify the microscopic curvature or finish of any particular specimen.
    if body.shape in ('Pipe', 'Rod'):
        return .5 * body.width
    return .31 * math.sqrt(body.width * body.depth)


def _surface_profile(seed, hardness, slip_speed, internal_rate, roughness_scale):
    """Periodic height map and piecewise slope. Height is in metres."""
    rng = np.random.RandomState(int(seed) & 0xffffffff)
    n, dx = 2048, 15.e-6
    u = 2. * math.pi * np.arange(n) / n
    height = np.zeros(n)
    # Roughness includes long machining marks and shorter asperities. Its
    # time spectrum emerges from slip across the surface at the contact.
    for harmonic, amplitude in ((11, 3.2), (23, 2.7), (39, 1.55), (67, 1.05),
                                (107, .75), (173, .54), (269, .30), (353, .16)):
        # Band-limit the roughness seen by a moving contact to the solver
        # rate. The geometry map supplies the surface drive at every speed.
        phase = rng.uniform(0., 2.*math.pi)
        spatial_rate = abs(slip_speed) * harmonic / (n * dx)
        transition = min(1., max(0., (spatial_rate/internal_rate - .25)/.20))
        gain = .5 + .5 * math.cos(math.pi * transition)
        height += gain * amplitude * np.sin(harmonic * u + phase)
    height *= roughness_scale * (1.1 - .25 * hardness) * 1.e-6
    height -= height[0]
    slopes = (np.roll(height, -1) - height) / dx
    return height.tolist(), slopes.tolist(), 1. / dx, float(np.max(np.abs(height)))


def _port_dynamics(a, b, pa, pb, state_a, state_b):
    pn = np.r_[pa.normal, -np.asarray(pb.normal)]
    pt = np.r_[pa.tangent, -np.asarray(pb.tangent)]
    p = np.stack([pn, pt])
    w0 = 2. * math.pi * np.r_[a.freqs, b.freqs]
    alpha = np.r_[a.decays, b.decays]
    wd = np.sqrt(w0*w0 - alpha*alpha)
    masses = np.r_[a.modal_masses, b.modal_masses]
    qa, va = state_a if state_a is not None else (a.q, a.v)
    qb, vb = state_b if state_b is not None else (b.q, b.v)
    q = np.r_[qa, qb]
    v = np.r_[va, vb]
    # z evolves exactly as z*=exp((-alpha+i*wd)*dt) in free flight; a
    # generalized impulse changes its real part by impulse / modal mass.
    z = np.array(v + alpha*q + 1j*wd*q, dtype=np.complex128)
    read = np.zeros((6, 2*len(z)))
    read[:2, 1::2] = p / wd
    read[2:4, 0::2] = p
    read[2:4, 1::2] = -p * alpha/wd
    # The last two readouts isolate A's velocity at the interaction point
    # for signed body-work accounting. The first four drive the contact.
    read[4:, :2*len(qa)] = read[2:4, :2*len(qa)]
    return z, read, -alpha + 1j*wd, p / masses, pn / wd


def simulate_contact(body_a, body_b, *, kind='Clash', force=.65, angle=55.,
                     point_a=.68, point_b=.55, sample_rate=32000,
                     state_a=None, state_b=None, roughness_seed=0,
                     electronics=None, relative_speed_m_s=None, load_n=None):
    """Return sample-bin impulses (N s). Positive values act on A, negative on B.

    Start with the two rough surfaces touching. Angle is measured from the
    local tangent. Relative speed is the prescribed motion of the rigid body
    frames; preexisting modal velocities add to the velocity at the contact.
    The normalized force control chooses an incoming speed when none is given.
    Scrape and Choke include a compliant external drive representing a hand.
    """
    if kind not in ('Tap', 'Clash', 'Scrape', 'Choke'):
        raise ValueError('Unknown contact style: ' + str(kind))
    if not all(math.isfinite(float(x)) for x in (force, angle, point_a, point_b)):
        raise ValueError('Contact controls must be finite.')
    drive = min(1., max(0., float(force)))
    speed = 3.*drive**1.1 if relative_speed_m_s is None else float(relative_speed_m_s)
    if not math.isfinite(speed) or not 0. <= speed <= 40.:
        raise ValueError('The instrument accepts relative speeds from 0 to 40 m/s.')
    point_a = min(1., max(0., float(point_a)))
    point_b = min(1., max(0., float(point_b)))
    rate = int(sample_rate)
    if rate < 8000:
        raise ValueError('Audio rate must be at least 8000 Hz.')
    if electronics is None:
        electronics = electronic_pair(body_a.material, body_b.material)
    factor_at = electronics.factor_scalar
    # Combine principal curvatures with a spherical-equivalent contact.
    # A contact starts at the current rest surface. Local flattening and
    # cold work influence curvature and yielding on subsequent contacts.
    ma = getattr(body_a, 'memory', None)
    mb = getattr(body_b, 'memory', None)
    sa = ma.surface(point_a) if ma is not None else {}
    sb = mb.surface(point_b) if mb is not None else {}
    radius_a = _contact_radius(body_a) * sa.get('radius_scale', 1.)
    radius_b = _contact_radius(body_b) * sb.get('radius_scale', 1.)
    roughness_scale = math.sqrt(sa.get('roughness_scale', 1.) * sb.get('roughness_scale', 1.))
    radius = 1. / (1./radius_a + 1./radius_b)
    if kind == 'Tap':
        radius *= .36  # Localized point contact instead of a broad patch.
    stiffness = (4./3.) * electronics.young_effective * math.sqrt(radius)
    pressure_k = stiffness / (math.pi * radius)
    # Representative indentation hardness (Pa). The softer surface sets
    # the loading envelope. Its high-indentation mean stress approaches H.
    ind_hardness = {'Steel': 3.4e9, 'Aluminum': .85e9, 'Brass': 1.25e9,
                    'Bronze': 1.7e9, 'Copper': .80e9, 'Titanium': 2.6e9}
    threshold = (2./3.) * min(ind_hardness[body_a.material] * (1. + sa.get('hardening', 0.)),
                              ind_hardness[body_b.material] * (1. + sb.get('hardening', 0.)))
    ky = stiffness * factor_at(threshold)
    dy = (threshold * math.pi * radius / ky)**2
    fy = ky * dy**1.5
    plastic_depth, max_plastic, plastic_work = 0., 0., 0.
    hardness = math.sqrt(body_a.hardness * body_b.hardness)
    port_a, port_b = body_a.port(point_a), body_b.port(point_b)
    z, read, poles, inv_drive, displacement_bound = _port_dynamics(
        body_a, body_b, port_a, port_b, state_a, state_b)
    if not (np.all(np.isfinite(z)) and np.all(np.isfinite(poles)) and
            np.all(np.isfinite(read)) and np.all(np.isfinite(inv_drive))):
        raise ValueError('Contact needs finite body motion and stable modal parameters.')
    modal_masses = np.r_[body_a.modal_masses, body_b.modal_masses]

    def stored_mode_energy(zz):
        disp = zz.imag / poles.imag
        vel = zz.real + poles.real*disp
        return .5 * float(modal_masses @ (vel*vel + abs(poles)**2 * disp**2))

    mode_energy_before = stored_mode_energy(z)
    inv_translation = float(1./body_a.mass + 1./body_b.mass)
    # Off-centre impulses also turn each rigid frame. Here n is normal
    # to both long axes; sliding crosses each shaft at a fixed pose angle.
    rot_a = ((point_a - body_a.center_fraction) * body_a.length)**2 / body_a.transverse_inertia
    rot_b = ((point_b - body_b.center_fraction) * body_b.length)**2 / body_b.transverse_inertia
    normal_inv_mass = inv_translation + rot_a + rot_b
    tangent_inv_mass = inv_translation + .19 * rot_a + .36 * rot_b
    reduced_mass = 1./normal_inv_mass
    cn = np.r_[port_a.normal, -np.asarray(port_b.normal)]
    local_mass = 1. / (normal_inv_mass + np.dot(cn, inv_drive[0]))
    held = kind in ('Choke', 'Scrape')
    radians = math.radians(min(90., max(0., float(angle))))
    # The signed slope of each deformed rest shape changes local incidence.
    # Half the relative angular change represents a shared contact normal.
    radians -= .5 * (math.atan(sa.get('slope', 0.)) - math.atan(sb.get('slope', 0.)))
    vn_start = speed * math.sin(radians)
    vt_start = speed * math.cos(radians)
    peak_drive = 0.
    if held and (drive > 0. or speed > 0.):
        peak_drive = (65. if kind == 'Choke' else 24.) * max(drive, min(1., speed/3.))
    if held and load_n is not None:
        if not math.isfinite(float(load_n)):
            raise ValueError('Holding force must be finite')
        peak_drive = min(80., max(0., float(load_n)))
    # Estimate Hertz time using the instantaneous point mass, including mode
    # participation. Use at least eight substeps across a fast elastic impact.
    initial = read.dot(z.view(np.float64))
    impact_speed = max(.12, abs(vn_start - float(initial[2])))
    hertz_time = 2.87 * (local_mass**2 / (radius * electronics.young_effective**2 *
                                           impact_speed)) ** .2
    # The legacy range uses the original step rule. For rapid contact,
    # include tangential participation when bounding the fastest response.
    resolution = 8.
    if impact_speed > 3. or speed > 3.:
        c = np.stack((cn, np.r_[port_a.tangent, -np.asarray(port_b.tangent)]))
        mobility = c @ inv_drive.T + np.diag((normal_inv_mass, tangent_inv_mass))
        fastest = 1. / float(np.linalg.eigvalsh(mobility)[-1])
        hertz_time *= (min(local_mass, fastest) / local_mass)**.4
        resolution = 10.
    sub = max(2, min(48, int(math.ceil(resolution / (hertz_time*rate)))))
    dt = 1. / (sub*rate)
    if kind == 'Scrape':
        limit = .075 + .105*(1. - math.sin(radians)) + .028*drive
    elif kind == 'Choke':
        limit = .078 + .025*drive
    else:
        lowest = min(float(np.min(body_a.freqs)), float(np.min(body_b.freqs)))
        limit = min(.055, max(.016, .002 + .9/max(18., lowest)))
    frames = int(math.ceil(limit*rate))
    normal_steps = np.zeros(frames*sub)
    tangent_steps = np.zeros(frames*sub)
    # Midpoint contact impulses, analytical free propagation between impulses.
    prop = np.exp(poles*dt)
    half_prop = np.exp(poles*(.5*dt))
    z *= half_prop
    z_reals = z.view(np.float64)
    normal_kick = prop * inv_drive[0]
    tangent_kick = prop * inv_drive[1]
    normal_x, tangent_x = map(float, initial[:2])
    normal_v, tangent_v = vn_start, vt_start
    height, slope, inv_dx, max_height = _surface_profile(
        roughness_seed, hardness, vt_start, rate * sub, roughness_scale)
    mask = len(height) - 1
    bristle = 0.
    fric_dynamic = .27 + .10*(1. - hardness)
    fric_static = fric_dynamic + .12
    # Hunt-Crossley velocity loss; values set a representative dry-metal loss,
    # distinct from the energy that is reversibly stored in the bodies.
    loss = (.16 + .32*(1. - hardness)) / max(.45, impact_speed)
    if kind == 'Tap':
        loss *= 1.6
    peak, max_pressure, max_eos, jn_total, jt_total = 0., 0., 1., 0., 0.
    friction_loss, normal_loss, slip_distance = 0., 0., 0.
    first, last, contacts = None, 0, 0
    touching = False
    # Velocity relaxation gives the hand driver finite mechanical impedance.
    hand_drag = (38. if kind == 'Choke' else 24.) * reduced_mass
    # ΔK from an impulse J is J·v_before + ½ JᵀM⁻¹J. Project onto each
    # body separately so vibration imported from a prior hit can flow back.
    def quadratic_form(port, body):
        n, t, m = port.normal, port.tangent, body.modal_masses
        return (float(n @ (n/m)), float(n @ (t/m)), float(t @ (t/m)))

    ann, ant, att = quadratic_form(port_a, body_a)
    bnn, bnt, btt = quadratic_form(port_b, body_b)
    work_a, work_b, hand_work = 0., 0., 0.
    spring_energy = 0.
    time_span = frames*sub
    for k in range(time_span):
        qn, qt, qvn, qvt, v_an, v_at = read.dot(z_reals).tolist()
        tn = (k+.5)*dt
        drive_n = 0.
        drive_t = 0.
        if held and peak_drive:
            ramp = min(1., tn/.006, max(0., (limit - tn)/.016))
            load = ramp*ramp*(3. - 2.*ramp)
            drive_n = load * (peak_drive - hand_drag*normal_v)
            target = vt_start if kind == 'Scrape' else 0.
            drive_t = load * hand_drag * (target - tangent_v)
        rigid_vn = normal_v + .5*dt*normal_inv_mass*drive_n
        rigid_vt = tangent_v + .5*dt*tangent_inv_mass*drive_t
        slip = rigid_vt - qvt
        travel = tangent_x + .5*dt*rigid_vt - qt
        u = travel * inv_dx
        if not math.isfinite(u + rigid_vn + qn + qvn):
            raise ValueError('Contact integration exceeded the numerical range.')
        index = math.floor(u)
        j = index & mask
        grad = slope[j]
        surface = height[j] + grad * (u-index) / inv_dx
        depth = normal_x + .5*dt*rigid_vn - qn + surface
        n_force, t_force, spring_energy = 0., 0., 0.
        if plastic_depth and abs(slip) > .001:
            # Sliding brings fresh material under the contact footprint.
            footprint = max(40.e-6, 2.*math.sqrt(radius * max(dy, depth)))
            plastic_depth *= max(0., 1. - abs(slip)*dt/footprint)
        elastic_depth = depth - plastic_depth
        if elastic_depth > 0.:
            vn = rigid_vn - qvn + grad*slip
            root = math.sqrt(elastic_depth)
            pressure = pressure_k * root
            eos = factor_at(pressure)
            elastic = stiffness*elastic_depth*root*eos
            if depth > dy:
                # Tangent continuation of Hertz loading at initial yield.
                # Beyond yield the contact can flatten. Unloading follows a
                # Hertz branch about the remaining local indentation.
                envelope = fy * (1. + 1.5 * (depth / dy - 1.))
                if elastic > envelope:
                    elastic_depth = (envelope / (stiffness * eos))**(2./3.)
                    indentation = max(plastic_depth, depth - elastic_depth)
                    plastic_work += envelope * (indentation - plastic_depth)
                    plastic_depth = indentation
                    max_plastic = max(max_plastic, indentation)
                    root = math.sqrt(elastic_depth)
                    elastic = envelope
            pressure = elastic / (math.pi * radius * depth)
            n_force = max(0., elastic*(1. + loss*vn))
            if n_force > 0.:
                if not touching:
                    contacts += 1
                first = k if first is None else first
                last = k
                peak = max(peak, n_force)
                max_pressure = max(max_pressure, pressure)
                max_eos = max(max_eos, eos)
                normal_loss += max(0., (n_force-elastic)*vn)*dt
                # Tangential bristle loading with a Coulomb return mapping.
                kt = .78 * 1.5 * stiffness * root * eos
                trial = (bristle + slip*dt) * kt
                mu = fric_dynamic + (fric_static-fric_dynamic)*math.exp(
                    -min(50., (slip/.035)**2))
                bound = mu*n_force
                friction = max(-bound, min(bound, trial))
                new_bristle = friction / kt
                plastic_slip = bristle + slip*dt - new_bristle
                friction_loss += max(0., friction*plastic_slip)
                slip_distance += abs(plastic_slip)
                bristle = new_bristle
                spring_energy = .4*elastic*elastic_depth + .5*kt*bristle*bristle
                # Work-conjugate slope contribution from h(s) in the gap.
                t_force = friction + grad*n_force
        touching = n_force > 0.
        if not touching:
            bristle = 0.
        jn, jt = n_force*dt, t_force*dt
        old_vn, old_vt = normal_v, tangent_v
        normal_v += normal_inv_mass*(drive_n*dt - jn)
        tangent_v += tangent_inv_mass*(drive_t*dt - jt)
        hand_work += .5 * dt * (drive_n*(normal_v + old_vn) + drive_t*(tangent_v + old_vt))
        normal_x += .5*dt*(normal_v + old_vn)
        tangent_x += .5*dt*(tangent_v + old_vt)
        z *= prop
        if jn:
            work_a += jn*v_an + jt*v_at + .5*(ann*jn*jn + 2.*ant*jn*jt + att*jt*jt)
            work_b += jn*(qvn - v_an) + jt*(qvt - v_at) + .5*(bnn*jn*jn + 2.*bnt*jn*jt + btt*jt*jt)
            normal_steps[k] = jn
            tangent_steps[k] = jt
            jn_total += jn
            jt_total += jt
            z += normal_kick*jn + tangent_kick*jt
        if not held and not touching and normal_v < 0. and k % (sub*8) == 0:
            # Once even the maximal future free modal excursion and roughness
            # cannot close the receding gap, a later recontact is impossible.
            bound = np.abs(displacement_bound).dot(np.abs(z))
            if normal_x + max_height < -bound:
                break

    # Two positive low-pass box filters operate at the substep rate, before
    # decimation. Integrating their output in sample bins adds a third box.
    # This suppresses aliasing, preserves impulse and cannot add tensile lobes.
    if first is None:
        n = np.zeros(1, dtype=np.float64)
        t = np.zeros_like(n)
    else:
        box = np.ones(sub) / sub
        prefilter = np.convolve(box, box)

        def bins(history):
            filtered = np.convolve(history[:last+1], prefilter)
            pad = (-len(filtered)) % sub
            if pad:
                filtered = np.pad(filtered, (0, pad), mode='constant')
            return filtered.reshape(-1, sub).sum(axis=1)

        n, t = bins(normal_steps), bins(tangent_steps)
    restitution = max(0., -normal_v / vn_start) if vn_start > 1.e-8 and not held else None
    initial_rigid = .5 * (vn_start**2/normal_inv_mass + vt_start**2/tangent_inv_mass)
    final_rigid = .5 * (normal_v**2/normal_inv_mass + tangent_v**2/tangent_inv_mass)
    transferred = work_a + work_b
    # Solve two independent sides of the energy balance. One starts at the
    # prescribed motion and hand work. The other sums modal work, recoverable
    # spring energy and the friction, viscosity and plastic-work estimates.
    # Scale the three loss estimates together if their discrete quadrature
    # overshoots the remaining budget. Never count plastic work twice as heat.
    available_loss = initial_rigid + hand_work - final_rigid - transferred - spring_energy
    raw_loss = friction_loss + normal_loss + plastic_work
    if raw_loss > 0.:
        weight = min(1., max(0., available_loss/raw_loss))
        plastic_work *= weight
        normal_loss *= weight
        friction_loss *= weight
    dissipated = plastic_work + normal_loss + friction_loss
    heat_estimate = normal_loss + friction_loss + .9*plastic_work
    mode_energy_after = stored_mode_energy(z/half_prop)
    # Structural free-decay channels also include support and air radiation.
    # They are separate from the estimated heat generated at the interface.
    modal_loss = max(0., mode_energy_before + transferred - mode_energy_after)
    diagnostics = dict(
        impact_energy_j=float(initial_rigid), driver_work_j=float(hand_work),
        transferred_energy_j=float(transferred), body_work_a_j=float(work_a), body_work_b_j=float(work_b),
        deformation_work_j=float(plastic_work), heat_estimate_j=float(heat_estimate),
        dissipated_energy_j=float(dissipated), elastic_contact_j=float(spring_energy),
        energy_residual_j=float(available_loss-dissipated), modal_loss_j=float(modal_loss),
        peak_force_n=float(peak), impulse_ns=float(jn_total),
        tangent_impulse_ns=float(jt_total), speed_m_s=float(speed),
        duration_ms=float(0. if first is None else (last-first+1)*dt*1.e3),
        contacts=int(contacts), restitution=restitution,
        peak_mean_pressure_pa=float(max_pressure), electronic_factor=float(max_eos),
        sliding_work_j=float(friction_loss), damping_work_j=float(normal_loss),
        slip_distance_m=float(slip_distance), substeps=sub, preload_n=float(peak_drive),
        normal_in_m_s=float(vn_start), normal_out_m_s=float(normal_v),
        peak_residual_indent_m=float(max_plastic), plastic_work_j=float(plastic_work),
        translation_reduced_mass_kg=float(1./inv_translation), reduced_mass_kg=float(reduced_mass), local_mass_kg=float(local_mass))
    if not all(math.isfinite(v) for v in diagnostics.values() if v is not None):
        raise ValueError('Contact integration produced a nonfinite result.')
    return ContactTrace(n, t, diagnostics)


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


def _clash_loading(force, rate):
    # Complement the elastic body modes with the pressure increases that
    # launch short local waves. A peak follower holds through the rapid
    # oscillations of one compressed patch but releases between impacts.
    # The forcing is in newtons after integration over each sample bin.
    release = math.exp(-1. / (.0035 * rate))
    held = 0.
    launch = np.empty(len(force))
    for i, value in enumerate(force):
        previous = release * held
        launch[i] = max(0., value - previous)
        held = max(previous, value)
    return launch


def _clash_band(rate, lo, hi, order=3):
    """Causal minimum-phase broad-band FIR, with a soft Nyquist cut."""
    n = 1 << int(math.ceil(math.log(max(64., .005 * rate), 2)))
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
    return kernel / max(1.e-12, np.linalg.norm(kernel))


def _clash_plate_returns(body, position, rate, rng, t):
    """Brief radiation from the vibrating flat faces behind the impact front."""
    # The resolved low-mid bending and twisting shapes provide the natural
    # length scales of the broad faces. The short packets here represent
    # energy crossing a radiating patch. Their lifetime is the residence
    # time of the packet on that patch, independent of late modal decay.
    mask = ((body.freqs > 580.) & (body.freqs < min(2600., .38*rate))
            & (body.mode_families != 'guard'))
    freq = body.freqs[mask]
    if not len(freq):
        return np.zeros_like(t)
    port = body.port(position)
    width = np.exp(-.5 * (np.log(freq / 1320.) / .62)**2)
    weights = (port.normal[mask] + .16 * port.tangent[mask]) * width
    weights /= math.sqrt(len(freq))
    rigidity = body.young * body.depth**2 / (12. * body.density * (1.-body.poisson**2))
    group_speed = 2. * math.sqrt(2.*math.pi*1320. * math.sqrt(rigidity))
    crossing = body.length / group_speed
    # Mean group delay is common to the band. Individual patch lengths
    # decorrelate the arrivals from the two ends at successive traversals.
    # Nothing in the packet changes pitch as it dies away.
    end = np.where(np.arange(len(freq)) % 2, position, 1. - position)
    start = crossing * (end + rng.uniform(.12, .69, len(freq)))
    dwell = .0018 + .57 * crossing + rng.uniform(0., .0013, len(freq))
    out = np.zeros_like(t)
    for reflection in range(3):
        arrival = start + reflection * crossing * rng.uniform(1.6, 2.4, len(freq))
        age = np.maximum(0., t[None,:] - arrival[:,None])
        phase = rng.uniform(-math.pi, math.pi, len(freq))
        rise = -np.expm1(-age/.00035)
        carriers = np.sin(2.*math.pi*freq[:,None]*age + phase[:,None])
        packet = rise * np.exp(-age/dwell[:,None]) * carriers
        out += .68**reflection * np.sum(weights[:,None]*packet, axis=0)
    fade = min(len(t), max(2, int(.004 * rate)))
    out[-fade:] *= np.cos(np.linspace(0., math.pi/2., fade))**2
    return out


def _clash_packet(body, position, rate, rng, hardness):
    # Width, wall thickness and perimeter change the balance between the
    # brief edge sound and the darker return from the section. This is an
    # effective radiation model for Foley synthesis. The global body modes
    # that follow already have their own solution and decay.
    params = {
        'Blade':   (1250., 7200., .0027, 790., .0018, .0067),
        'Pipe':    (810., 5000., .0036, 535., .0032, .0037),
        '2×4 bar': (720., 4700., .0021, 425., .0021, .00044),
        'Rod':     (1450., 7650., .0023, 1010., .0017, .0017),
    }
    low, high, scatter_tau, body_lo, body_tau, gain = params[body.shape]
    stock = {'Blade': .038, 'Pipe': .048, '2×4 bar': .1016, 'Rod': .021}
    section = (stock[body.shape] / body.width)**.30
    wavespeed = math.sqrt(body.young/body.density) / 5050.
    color = section * wavespeed**.48
    high *= color * (.58 + .55*hardness)
    low *= color
    band = _clash_band(rate, min(low, .22*rate), min(high, .435*rate))
    dark = _clash_band(rate, min(body_lo*color*.68, .14*rate),
                       min(body_lo*color*2.05, .32*rate), 3)
    # Direct pressure front, then much weaker scattering. Both bands are
    # causal. All frequencies arrive together at the start of each packet.
    n = int(math.ceil(9. * max(scatter_tau, body_tau) * rate))
    t = np.arange(n) / float(rate)
    direct = np.zeros(max(len(band), len(dark)))
    direct[:len(band)] += 1.15 * band
    direct[:len(dark)] += .82 * dark
    # An impulsive physical wavefront has a fixed peak in continuous time.
    # The unit-noise-power FIR normalization introduces sqrt(1/rate).
    direct *= math.sqrt(rate / 48000.)
    ir = np.zeros(n)
    transit = body.length / math.sqrt(body.young/body.density)
    end_delay = 2. * transit * max(.08, min(position, 1. - position))
    # The earliest extensional return comes from the nearest free end.
    offset = max(1, int(round(end_delay * rate)))
    end = min(n, offset + len(band))
    if end > offset:
        ir[offset:end] -= .32 * math.sqrt(rate / 48000.) * band[:end-offset]
    bright_scatter = np.convolve(rng.standard_normal(n), band)[:n]
    dark_scatter = np.convolve(rng.standard_normal(n), dark)[:n]
    scatter_rise = -np.expm1(-t/.00027)
    ir += scatter_rise * (.205 * bright_scatter * np.exp(-t/scatter_tau)
                         + .115 * dark_scatter * np.exp(-t/body_tau))
    if body.shape == 'Blade':
        ir += 2.15 * _clash_plate_returns(body, position, rate, rng, t)
    return direct, ir, gain


def impact_attack_patches(body_a, body_b, trace, point_a, point_b, rate,
                          seed=0, kind='Clash'):
    """Generated sound at the four body patches and the shared contact point.

    trace.normal and trace.tangent carry sample-bin impulses in N s.
    Output may extend past their last sample and must overlap later events.
    The fixed gains set approximate pressure at 1 m; there is no take
    normalization, prerecorded onset or prerecorded impulse response.
    """
    normal = np.asarray(trace.normal, dtype=float) * rate
    if not len(normal) or not np.any(normal > 0.):
        return np.empty((0, 5), dtype=np.float32)
    tangent = np.asarray(trace.tangent, dtype=float) * rate
    launch = _clash_loading(normal, rate)
    # Rough sliding contacts contribute little discrete clack at a steady
    # load. Their existing friction-driven structural sound remains present.
    slip = float(np.sum(np.abs(tangent))) / max(1.e-12, float(normal.sum()))
    hard = math.sqrt(body_a.hardness * body_b.hardness)
    patches = []
    fronts = []
    for index, (body, position) in enumerate(((body_a, point_a), (body_b, point_b))):
        rng = np.random.RandomState((int(seed) + 0x9e3779b9 * (index+1)) & 0xffffffff)
        direct, packet, gain = _clash_packet(body, position, rate, rng, hard)
        size = len(normal) + len(packet) - 1
        nfft = 1 << (size-1).bit_length()
        drive = np.fft.rfft(launch, nfft)
        wave = np.fft.irfft(drive*np.fft.rfft(packet, nfft), nfft)[:size]
        front = np.fft.irfft(drive*np.fft.rfft(direct, nfft), nfft)
        fronts.append(gain * front[:len(normal)+len(direct)-1])
        # The broadband grain here describes sliding during actual traction.
        # Its amplitude follows the tangential load every sample. It cannot
        # continue after separation except for the few samples of its FIR.
        if slip > .005:
            band = _clash_band(rate, min(2200., .19*rate), min(7200., .40*rate))
            friction = np.convolve(rng.standard_normal(len(normal))*np.abs(tangent), band)
            count = min(len(wave), len(friction))
            wave[:count] += (.09 if kind in ('Scrape','Choke') else .035) * friction[:count]
        # Assign outgoing pressure to the nearby radiating half; the ears
        # and every reflection receive it through the usual spatial path.
        share = min(1., max(0., (position-.25)*2.))
        left = gain * (1.-share)
        right = gain * share
        patches.append(np.column_stack((left*wave, right*wave)))
    count = max(len(x) for x in patches)
    pressure = np.zeros((count, 5), dtype=np.float32)
    for i, (part, front) in enumerate(zip(patches, fronts)):
        pressure[:len(part), 2*i:2*i+2] = part
        # Both specimens launch the initial coherent compression from one
        # location, independent of the microphone or body patch positions.
        pressure[:len(front), 4] += front
    return pressure


INTERACTIONS = ('Tap', 'Clash', 'Scrape', 'Choke')
# One fixed microphone gain across takes. This is digital listening gain.
PASCAL_FULL_SCALE = 7.0


ActiveContact = namedtuple('ActiveContact',
                           'start end port_a port_b normal tangent trace')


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


class MetalEngine:
    def __init__(self, body_a, body_b, sample_rate=48000, seed=0, scene=DEFAULT_SCENE):
        self.bodies = (body_a, body_b)
        for body in self.bodies:
            attach_material_memory(body)
        self.material_log = None
        self.output_stage = StereoCeiling(sample_rate)
        self.sample_rate = int(sample_rate)
        self.ears = AcousticPath(self.bodies, self.sample_rate, scene)
        self.electronics = electronic_pair(body_a.material, body_b.material)
        self.tail_seconds = self.ears.duration + min(8., max(1.25, .26 + 6.8 * max(
            float(max(body_a.tau)), float(max(body_b.tau)))))
        self.frame = 0
        self.surface_seed = int(seed) & 0xffffffff
        self._queue = []
        self._serial = itertools.count()
        self.active = []
        self.attacks = []
        self.last_contact = None
        self.contact_log = None
        self.prepared = {}
        self.capture = None

    def strike(self, kind='Clash', force=.7, angle=58., point_a=.67, point_b=.54, load_n=None, relative_speed_m_s=None):
        kwargs = dict(kind=kind, force=force, angle=angle, point_a=point_a, point_b=point_b, load_n=load_n, relative_speed_m_s=relative_speed_m_s)
        self.schedule([kwargs])

    def schedule(self, events):
        prepared = []
        for event in events:
            kwargs = dict(event)
            when = float(kwargs.pop('time', 0.))
            if not math.isfinite(when) or when < 0.:
                raise ValueError('Each onset must be in seconds from the start of the take')
            hit = dict(kind='Clash', force=.7, angle=58., point_a=.67, point_b=.54, load_n=None, relative_speed_m_s=None)
            unknown = kwargs.keys() - hit.keys()
            if unknown:
                raise ValueError('Unknown contact controls: ' + str(unknown))
            hit.update(kwargs)
            if hit['kind'] not in INTERACTIONS:
                raise ValueError('Unknown contact type')
            if hit['relative_speed_m_s'] is not None:
                speed = float(hit['relative_speed_m_s'])
                if not math.isfinite(speed) or not 0. <= speed <= 40.:
                    raise ValueError('Drive speed must be between 0 and 40 m/s')
                hit['relative_speed_m_s'] = speed
            if hit['load_n'] is not None:
                load = float(hit['load_n'])
                if not math.isfinite(load):
                    raise ValueError('Holding force must be finite')
                hit['load_n'] = max(0., min(80., load))
            for key in ('force', 'angle', 'point_a', 'point_b'):
                x = float(hit[key])
                if not math.isfinite(x):
                    raise ValueError('Contact controls must be finite')
                hit[key] = max(0., min(90. if key == 'angle' else 1., x))
            prepared.append((self.frame + int(round(when * self.sample_rate)), hit))
        if prepared:
            # A newly inserted hit changes the future surface velocities.
            self.prepared.clear()
        for frame, hit in prepared:
            heapq.heappush(self._queue, (frame, next(self._serial), hit))

    def prepare_sequence(self, cancel=None):
        """Solve expensive contacts once ahead, using the exact evolving state.

        Retain force traces, not audio. A manual intervention invalidates the
        future traces so later contacts respond to the changed motion.
        """
        if not self._queue:
            return
        trial = deepcopy(self)
        trial.capture = {}
        trial.material_log = None
        last = max(item[0] for item in self._queue)
        while trial.frame <= last:
            if cancel and cancel():
                raise InterruptedError('Performance cancelled')
            trial._source_frames(min(2048, last + 1 - trial.frame))
        self.prepared = trial.capture

    def _begin(self, hit, ticket):
        held = hit['kind'] in ('Scrape', 'Choke')
        speed = hit.get('relative_speed_m_s')
        idle = speed == 0. if speed is not None else hit['force'] == 0.
        if idle and not (held and hit.get('load_n')):
            return
        a, b = self.bodies
        # The same points on the same virtual specimens have the same rough
        # surface. Repeated probe differences can then come from their state.
        seed = (self.surface_seed ^ int(round(hit['point_a'] * 4096)) * 73856093
                ^ int(round(hit['point_b'] * 4096)) * 19349663) & 0xffffffff
        trace = self.prepared.pop(ticket, None)
        if trace is None:
            trace = simulate_contact(a, b, sample_rate=self.sample_rate,
                                     roughness_seed=seed, electronics=self.electronics, **hit)
        if self.capture is not None:
            self.capture[ticket] = trace
        self.last_contact = dict(trace.diagnostics)
        self.last_contact['kind'] = hit['kind']
        # Keep a downsampled envelope for the touch display. This is the
        # actual sample-integrated normal contact force, in newtons.
        normal = np.asarray(trace.normal)
        limit = np.flatnonzero(normal > 1e-15)
        envelope = normal[:int(limit[-1]) + 1] if len(limit) else np.zeros(1)
        stride = max(1, int(math.ceil(len(envelope) / 160.)))
        self.last_contact['curve'] = self.sample_rate * np.maximum.reduceat(
            envelope, np.arange(0, len(envelope), stride))
        if self.contact_log is not None:
            self.contact_log.append((self.frame, self.last_contact))
        if len(normal) and trace.diagnostics.get('contacts', 0):
            self.active.append(ActiveContact(
                self.frame, self.frame + len(normal), a.port(hit['point_a']),
                b.port(hit['point_b']), normal * self.sample_rate,
                trace.tangent * self.sample_rate, trace))
            # The short acoustic response to local contact is independent of
            # the integration clock for the two bodies. Let it finish across
            # block boundaries and across later hits. Preflight only needs
            # the mechanical state of the two bodies.
            if self.capture is None:
                attack = impact_attack_patches(
                    a, b, trace, hit['point_a'], hit['point_b'], self.sample_rate,
                    seed=(seed ^ ((ticket + 1) * 2654435761)) & 0xffffffff,
                    kind=hit['kind'])
                if len(attack):
                    self.attacks.append((self.frame, attack))


    def _complete_contacts(self):
        # Commit once, after both bodies accepted the entire force history
        # and before solving any other contact beginning on this sample.
        for c in self.active:
            if c.end == self.frame:
                apply_contact_memory(self.bodies[0], self.bodies[1],
                                     c.port_a.position, c.port_b.position, c.trace)
                if self.material_log is not None:
                    summary = tuple(body.memory.summary() for body in self.bodies)
                    snapshots = tuple(body.memory.snapshot() for body in self.bodies)
                    self.material_log.append((self.frame, summary, snapshots))
        self.active = [c for c in self.active if c.end > self.frame]


    def _source_frames(self, frames):
        """Advance the bodies and the contact source on the same audio clock."""
        frames = int(frames)
        if frames < 0:
            raise ValueError('Frame count must be nonnegative')
        patches = np.empty((frames, 5))
        patches[:, 4] = 0.
        index = 0
        while index < frames:
            while self._queue and self._queue[0][0] <= self.frame:
                _, ticket, hit = heapq.heappop(self._queue)
                self._begin(hit, ticket)
            count = min(512, frames - index)
            if self._queue:
                count = min(count, self._queue[0][0] - self.frame)
            # End the slice at the earliest force trace boundary. Recontacts
            # and tangential traction remain sample aligned on both bodies.
            drives_a, drives_b = [], []
            for c in self.active:
                count = min(count, c.end - self.frame)
            for c in self.active:
                off = self.frame - c.start
                norm = c.normal[off:off+count]
                tang = c.tangent[off:off+count]
                drives_a.append((c.port_a, norm, tang))
                drives_b.append((c.port_b, -norm, -tang))
            patches[index:index+count, :2] = self.bodies[0].render(count, drives_a)
            patches[index:index+count, 2:4] = self.bodies[1].render(count, drives_b)
            if self.attacks:
                for start, attack in self.attacks:
                    offset = self.frame - start
                    available = min(count, len(attack) - offset)
                    if available > 0:
                        patches[index:index + available] += attack[offset:offset + available]
                self.attacks = [(start, attack) for start, attack in self.attacks
                                if start + len(attack) > self.frame + count]
            self.frame += count
            if self.active:
                self._complete_contacts()
            index += count
        return patches

    def render_pressure(self, frames):
        """Binaural pressure in Pa at the two ears, before microphone gain."""
        sources = self._source_frames(frames)
        return self.ears.render(sources) if len(sources) else np.empty((0, 2))

    def render(self, frames):
        pressure = self.render_pressure(frames) / PASCAL_FULL_SCALE
        mic = self.output_stage.process(pressure)
        return np.rint(np.clip(mic, -1., 1.) * 32767.).astype('<i2')


def write_tail(path, engine, end_frame, cancel=None):
    """Render from the current cursor, preserving ongoing contacts and echoes."""
    fade = max(2, int(round(.035 * engine.sample_rate)))
    with wave.open(str(path), 'wb') as wav:
        wav.setparams((2, 2, engine.sample_rate, 0, 'NONE', 'not compressed'))
        while engine.frame < end_frame:
            if cancel is not None and cancel():
                raise InterruptedError('Render cancelled')
            start = engine.frame
            pcm = engine.render(min(2048, end_frame - start))
            if engine.frame > end_frame - fade:
                gain = np.minimum(1., (end_frame - 1 - np.arange(start, engine.frame)) / (fade - 1))
                pcm = np.rint(pcm * gain[:, None]).astype('<i2')
            wav.writeframesraw(pcm.tobytes())


def render_wav(path, body_a, body_b, events, sample_rate=48000, seed=0, cancel=None,
               scene=DEFAULT_SCENE):
    engine = MetalEngine(body_a, body_b, sample_rate, seed, scene)
    events = list(events)
    engine.schedule(events)
    last = max((event.get('time', 0.) for event in events), default=0.)
    end = int(round((last + engine.tail_seconds) * sample_rate))
    write_tail(path, engine, end, cancel)
    return end / sample_rate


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



# Continuous contact-field instrument. No rendered source or read head.
RATE=48000
BLOCK=512
Spec=namedtuple('Spec','material shape length size')
SWORDS=(Spec('Steel','Blade',.88,1.),Spec('Steel','Blade',.79,.88))
PIPES=(Spec('Steel','Pipe',1.18,1.35),Spec('Steel','Pipe',.81,1.03))
DEFAULT=dict(position=-.55,depth=1.,rate=2.,speed=10.,angle=61.,texture=.32,width=.035,volume=.75)

class FIR:
    def __init__(self,h):
        self.h=np.asarray(h); self.tail=np.zeros(len(h)-1)
    def run(self,x):
        y=np.convolve(x,self.h); n=len(x); y[:len(self.tail)]+=self.tail
        self.tail=y[n:].copy(); return y[:n]

class ContactField:
    def __init__(self,pair=SWORDS,scene=DEFAULT_SCENE):
        self.bodies=[make_structure(*s,RATE,a) for s,a in zip(pair,(1.02,-.97))]
        self.ports=[b.port(p) for b,p in zip(self.bodies,(.66,.53))]
        self.ears=AcousticPath(self.bodies,RATE,scene)
        self.ceiling=StereoCeiling(RATE); self.rng=np.random.RandomState(4709)
        self.phase=0.; self.micro=0.; self.prev=0.; self.held=0.; self.params=DEFAULT.copy()
        a,b=self.bodies; self.radius=1/(1/_contact_radius(a)+1/_contact_radius(b))
        self.k=4/3*electronic_pair(a.material,b.material).young_effective*math.sqrt(self.radius)
        self.mass=1/(1/a.mass+1/b.mass); self.filters=[]
        for body,p in zip(self.bodies,(.66,.53)):
            d,h,g=_clash_packet(body,p,RATE,self.rng,math.sqrt(a.hardness*b.hardness))
            self.filters.append((FIR(d*g),FIR(h*g),p))
        self.friction=FIR(_clash_band(RATE,1800,9000)); self.last_force=0.
    def render(self,n,controls):
        # Smooth control changes over each block, never reset oscillator phase.
        p={k:np.linspace(self.params[k],float(controls.get(k,self.params[k])),n) for k in DEFAULT}
        self.params={k:float(v[-1]) for k,v in p.items()}
        phase=self.phase+np.cumsum(p['rate']/RATE); self.phase=float(phase[-1]%1)
        # Signed interaction coordinate: negative is separation, zero is the
        # contact boundary. A narrow positive excursion is a hard clash.
        x=p['position']+p['depth']*np.cos(2*np.pi*phase)
        compression=np.clip(x/np.maximum(.002,p['width']),0,1)
        # Hertz energy balance sets the indentation scale. The imposed motion
        # is an actuator, not an unforced rigid-body collision trajectory.
        v=p['speed']*np.sin(np.deg2rad(p['angle']))
        delta=(1.25*self.mass*v*v/self.k)**.4
        # Soft pressure saturation approximates yielding at high indentation.
        peak=self.k*delta**1.5/(1+delta/(.0015+self.radius*.15))
        envelope=compression**1.5
        # Independent microscopic clock: fresh asperity motion at a held state.
        # Texture=0 gives a static load and hence no sustained radiation.
        micro=self.micro+np.cumsum((430+2900*compression+75*p['speed'])/RATE)
        self.micro=float(micro[-1]%1)
        rough=.5+.27*np.sin(2*np.pi*micro)+.13*np.sin(2*np.pi*micro*2)+.10*self.rng.uniform(-1,1,n)
        force=peak*envelope*(1-p['texture']+p['texture']*rough)
        tangent=.22*p['texture']*force*np.cos(np.deg2rad(p['angle']))*np.sin(2*np.pi*micro)
        # Positive loading launches broadband stress waves. Keep follower
        # history across blocks, rather than restarting an attack per block.
        launch=np.empty(n); held=self.held; decay=math.exp(-1/(.0035*RATE))
        for i,f in enumerate(force):
            old=held*decay; launch[i]=max(0,f-old); held=max(old,f)
        self.held=held; self.last_force=float(force[-1]); src=np.zeros((n,5))
        for i,(body,port,filters) in enumerate(zip(self.bodies,self.ports,self.filters)):
            sign=1 if i==0 else -1
            src[:,2*i:2*i+2]=body.render(n,[(port,sign*force,sign*tangent)])
            front,scatter,pos=filters; w=np.clip((pos-.25)*2,0,1)
            s=scatter.run(launch); src[:,2*i]+=s*(1-w); src[:,2*i+1]+=s*w
            src[:,4]+=front.run(launch)
        src[:,4]+=.00012*self.friction.run(self.rng.standard_normal(n)*np.abs(tangent))
        audio=self.ceiling.process(self.ears.render(src)/PASCAL_FULL_SCALE*p['volume'][:,None])
        return np.rint(np.clip(audio,-.98,.98)*32767).astype('<i2')

def demo(path):
    e=ContactField(); p=DEFAULT.copy()
    with wave.open(path,'wb') as w:
        w.setparams((2,2,RATE,0,'NONE','not compressed'))
        for i in range(int(10*RATE/BLOCK)):
            t=i*BLOCK/RATE
            if t<2: p.update(rate=2.,position=-.94,depth=1.,texture=.16)
            elif t<5: p.update(rate=2*2**((t-2)*2.4),position=-.94,depth=1.,texture=.16)
            elif t<8: p.update(rate=0.,depth=0.,position=.025+.023*math.sin(t*5),texture=.8)
            else: p.update(rate=0.,depth=0.,position=-.5,texture=0.)
            w.writeframes(e.render(BLOCK,p).tobytes())

class Live(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True); self.controls=DEFAULT.copy(); self.pair=SWORDS
        self.stop_event=threading.Event(); self.status='Starting'; self.rebuild=True
    def run(self):
        out=None
        try:
            while not self.stop_event.is_set():
                if self.rebuild:
                    self.rebuild=False
                    if out: out.close()
                    out=None; self.status='Building metal'; e=ContactField(self.pair)
                    out=NativeOutput(RATE,BLOCK)
                    for _ in range(4): out.write(e.render(BLOCK,self.controls.copy()))
                    out.start(); self.status='Live'
                if out.queued_frames()<BLOCK*4: out.write(e.render(BLOCK,self.controls.copy()))
                else: time.sleep(.002)
        except Exception as exc: self.status=str(exc)
        finally:
            if out: out.close()


def main():
    import ui
    class Instrument(ui.View):
        def __init__(self):
            self.background_color='#10171c'; self.name='CONTACT FIELD'; self.live=Live(); self.rows=[]
            self.heading=ui.Label(text='CONTACT FIELD',text_color='#ffaf74',font=('AvenirNext-DemiBold',24)); self.add_subview(self.heading)
            self.status=ui.Label(text='Continuous collision synthesis',text_color='white',font=('AvenirNext-Regular',13)); self.add_subview(self.status)
            self.presets=ui.SegmentedControl(); self.presets.segments=['Swords','Pipes','Mixed']; self.presets.selected_index=0; self.presets.action=self.preset; self.add_subview(self.presets)
            self.scroll=ui.ScrollView(); self.add_subview(self.scroll)
            self.selectors=[]
            for i,spec in enumerate(SWORDS):
                for field,opts in [('material',list(MATERIALS)),('shape',list(SHAPES))]:
                    b=ui.Button(title='AB'[i]+' · '+getattr(spec,field),tint_color='#89d9cf'); b.action=self.choose(i,field,opts); self.scroll.add_subview(b); self.selectors.append(b)
            for key,title,lo,hi,log in [('position','Interaction position',-1,1,False),('depth','Motion depth',0,1.5,False),('rate','Motion rate · Hz',0,1200,True),('width','Compression width',.002,.5,True),('speed','Impact speed · m/s',0,40,False),('angle','Contact angle',0,90,False),('texture','Sustained excitation',0,1,False),('volume','Output',0,1,False)]:
                label=ui.Label(text_color='white',font=('AvenirNext-Medium',15)); slider=ui.Slider(); slider.tint_color='#ffaf74'
                def update(sender,k=key,l=lo,h=hi,g=log,lab=label,txt=title):
                    v=(math.expm1(sender.value*math.log1p(h-l))+l) if g else l+(h-l)*sender.value
                    self.live.controls[k]=v; lab.text='%s   %.3g'%(txt,v)
                slider.value=math.log1p(DEFAULT[key]-lo)/math.log1p(hi-lo) if log else (DEFAULT[key]-lo)/(hi-lo); slider.action=update; update(slider)
                self.scroll.add_subview(label); self.scroll.add_subview(slider); self.rows.append((label,slider))
            self.live.start(); self.update_interval=.2
        def choose(self,i,field,opts):
            def action(sender):
                pair=list(self.live.pair); old=getattr(pair[i],field); value=opts[(opts.index(old)+1)%len(opts)]; pair[i]=pair[i]._replace(**{field:value}); self.live.pair=tuple(pair); self.live.rebuild=True; sender.title='AB'[i]+' · '+value
            return action
        def preset(self,sender):
            self.live.pair=(SWORDS,PIPES,(SWORDS[0],PIPES[1]))[sender.selected_index]; self.live.rebuild=True
            for i,s in enumerate(self.live.pair):
                self.selectors[2*i].title='AB'[i]+' · '+s.material; self.selectors[2*i+1].title='AB'[i]+' · '+s.shape
        def layout(self):
            w=self.width; self.heading.frame=(16,10,w-32,36); self.status.frame=(16,46,w-32,24); self.presets.frame=(16,78,w-32,34); self.scroll.frame=(0,122,w,self.height-122)
            for i,b in enumerate(self.selectors): b.frame=(12+(i%2)*(w/2), (i//2)*36,w/2-24,34)
            for i,(l,s) in enumerate(self.rows): l.frame=(18,80+i*67,w-36,24); s.frame=(18,105+i*67,w-36,32)
            self.scroll.content_size=(w,80+len(self.rows)*67+20)
        def update(self): self.status.text=self.live.status+' · no audio source buffer'
        def will_close(self): self.live.stop_event.set()
    Instrument().present('fullscreen')

if __name__=='__main__':
    import sys
    if len(sys.argv)>2 and sys.argv[1]=='--demo': demo(sys.argv[2])
    else: main()