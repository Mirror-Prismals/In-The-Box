# -*- coding: utf-8 -*-
"""CLEAVAGE / a continuously driven glass fracture instrument.
Pythonista 3: Run. Desktop: python cleavage.py --demo cleavage_demo.wav
Requires NumPy, Pythonista ui and objc_util for live audio. No assets or samples.
Two plate-like glass specimens, with Hertzian contact, Griffith-inspired
cohesive bonds, local stress redistribution, and damage-dependent plate modes.
This is a reduced-order musical model, not a validated fracture simulator.
Regrowth is an explicitly artificial, externally powered synthesis process.
"""
from collections import namedtuple
from contextlib import contextmanager
from itertools import product
import ctypes, math, os, queue, threading, time, wave
import numpy as np

RATE=48000
BLOCK=480
TICK=48  # cohesive fracture solver: 1 ms; audio state: 48 kHz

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




# Young's modulus (Pa), density (kg/m^3), Poisson ratio, K_IC (Pa sqrt(m)),
# intrinsic modal loss factor. Representative values, not measured specimens.
Glass=namedtuple('Glass','E rho nu Kic loss')
GLASS={
    'Soda lime': Glass(70e9,2500.,.23,.75e6,.0017),
    'Borosilicate': Glass(64e9,2230.,.20,.76e6,.0010),
    'Fused silica': Glass(72e9,2200.,.17,.79e6,.00055),
    'Lead glass': Glass(56e9,3900.,.24,.62e6,.0026),
}
# Length, width and thickness in metres; each uses a plate approximation.
SHAPES={
    'Pane': (.36,.24,.0035),
    'Tile': (.20,.17,.006),
    'Shard': (.125,.077,.003),
    'Slab': (.29,.19,.012),
}
DEFAULT=dict(load=.68,rate=5.,depth=.28,regen=2.0,branch=.65,
             sweep=.16,position=.43,ring=.62,crack=.84,volume=.65,gate=0.)
PRESETS={
    'Hairline': dict(load=.65,rate=1.4,depth=.17,regen=.8,branch=.32,sweep=.10,ring=.77,crack=.72),
    'Chain reaction': dict(load=.88,rate=11.,depth=.40,regen=2.6,branch=.87,sweep=.38,ring=.60,crack=.90),
    'Crystal motor': dict(load=.61,rate=118.,depth=.48,regen=3.8,branch=.52,sweep=.24,ring=.72,crack=.72),
    'White fracture': dict(load=1.12,rate=53.,depth=.27,regen=7.5,branch=.92,sweep=.74,ring=.28,crack=1.),
    'Collapse': dict(load=1.30,rate=4.,depth=.44,regen=0.,branch=1.,sweep=.32,ring=.75,crack=1.),
}

def smoothstep(x):
    return x*x*(3.-2.*x)

class GlassPlate:
    """A spatial cohesive network projected onto a mass-normalized plate basis.

    Bond stiffness is a positive semidefinite rank-one contribution. A broken
    bond removes its contribution; restoring it adds that contribution back.
    Off-diagonal terms change eigenvectors, not only frequencies. q and v are
    conserved in the original basis when the damaged eigenbasis is replaced.
    The network is mesoscopic and the original basis is simply supported.
    """
    def __init__(self, material, shape, seed, view_angle):
        self.mat=GLASS[material]; self.length,self.width,self.thick=SHAPES[shape]
        self.view_angle=view_angle; self.mass=self.mat.rho*self.length*self.width*self.thick
        self.rng=np.random.RandomState(seed)
        nx,ny=8,6
        self.nodes=np.array([(i/(nx-1),j/(ny-1)) for j in range(ny) for i in range(nx)])
        pairs=[]
        for j in range(ny):
            for i in range(nx):
                for di,dj in ((1,0),(0,1),(1,1),(-1,1)):
                    if 0<=i+di<nx and 0<=j+dj<ny:pairs.append((j*nx+i,(j+dj)*nx+i+di))
        self.edges=np.array(pairs,dtype=int); a,b=self.nodes[self.edges[:,0]],self.nodes[self.edges[:,1]]
        self.mid=(a+b)*.5
        vec=(b-a)*[self.length,self.width]; self.seg=np.linalg.norm(vec,axis=1)
        self.direction=vec/self.seg[:,None]; nb=len(pairs)
        # Stress transfer only to bonds meeting at a crack tip, with stronger
        # transfer approximately ahead of the crack than back across it.
        self.adj=[]; self.weights=[]
        for i,(u,v) in enumerate(pairs):
            other=np.flatnonzero(np.any((self.edges==u)|(self.edges==v),axis=1)); other=other[other!=i]
            alignment=np.abs(self.direction[other]@self.direction[i]); wt=.42+.58*alignment
            self.adj.append(other); self.weights.append(wt/np.maximum(1.,wt.sum()))
        self.damage=np.zeros(nb); self.tip=np.zeros(nb); self.refractory=np.zeros(nb)
        self.flaw=np.clip(np.exp(self.rng.normal(math.log(55e-6),.57,nb)),12e-6,190e-6)
        self.threshold=self.mat.Kic/(1.12*np.sqrt(np.pi*self.flaw))
        self.fatigue=self.rng.exponential(1.,nb)
        self.vol=self.length*self.width*self.thick/nb
        self.Gc=self.mat.Kic**2*(1-self.mat.nu**2)/self.mat.E
        self.crack_speed=.38*math.sqrt(self.mat.E/(2*(1+self.mat.nu)*self.mat.rho))
        # Thin-plate bending dispersion, omega = sqrt(D/(rho*h)) * k^2.
        bend=self.thick*math.sqrt(self.mat.E/(12*self.mat.rho*(1-self.mat.nu**2)))
        candidates=sorted((bend*np.pi/2*((m/self.length)**2+(k/self.width)**2),m,k)
                         for m in range(1,24) for k in range(1,24))
        candidates=[c for c in candidates if c[0]<RATE*.395]
        # Preserve low modes and distribute the rest through the entire band.
        low=min(10,len(candidates)); rest=len(candidates)-low
        take=min(24,rest); indices=list(range(low))
        if take: indices+=list(low+np.unique(np.linspace(0,rest-1,take).astype(int)))
        chosen=np.array([candidates[i] for i in indices]); self.freq0=chosen[:,0]
        self.mx=chosen[:,1]*np.pi; self.my=chosen[:,2]*np.pi; self.nm=len(chosen)
        self.massnorm=2./math.sqrt(self.mass)
        X=self.mid[:,0,None]*self.mx; Y=self.mid[:,1,None]*self.my
        kx=self.mx/self.length; ky=self.my/self.width
        cx=self.direction[:,0,None]; cy=self.direction[:,1,None]
        phi=np.sin(X)*np.sin(Y)
        curv=-(cx*cx*kx*kx+cy*cy*ky*ky)*phi+2*cx*cy*kx*ky*np.cos(X)*np.cos(Y)
        # Polar whitening gives sum of all undamaged bond stiffnesses = K0.
        # Including tiny deterministic perturbation avoids alias singularities
        # in the coarse grid; modes are still the original plate functions.
        u,_,vt=np.linalg.svd(curv/np.maximum(1.,np.linalg.norm(curv,axis=0))+
                             self.rng.normal(0,1e-5,curv.shape),full_matrices=False)
        self.bonds=(u@vt)*(2*np.pi*self.freq0)[None,:]
        # Crack dipole: generalized release direction derived from local
        # curvature, with unit mass-normalized impulse norm for energy budget.
        self.moment=curv/np.maximum(1e-12,np.linalg.norm(curv,axis=1))[:,None]
        self.omega0=2*np.pi*self.freq0
        # Approximate patch radiation from area integral of acceleration.
        # Spatial phase accounts for finite wavelength and plate directivity.
        xx,yy=np.meshgrid(np.linspace(.035,.965,23),np.linspace(.04,.96,19)); xx=xx.ravel(); yy=yy.ravel()
        surf=np.sin(xx[:,None]*self.mx)*np.sin(yy[:,None]*self.my)*self.massnorm
        spatial=2*np.pi*self.freq0[None,:]/SOUND_SPEED*(.48*self.length*(xx[:,None]-.5)+.20*self.width*(yy[:,None]-.5))
        self.rad0=[]
        for mask in (xx<.5,xx>=.5):
            r=np.mean(surf[mask]*np.exp(1j*spatial[mask]),axis=0)
            # Opposite plate faces partly cancel at wavelengths larger
            # than the specimen. A compact dipole efficiency prevents the
            # large low bending modes from behaving as baffled pistons.
            corner=SOUND_SPEED/(2*np.pi*.28*min(self.length,self.width))
            efficiency=self.freq0/np.sqrt(self.freq0**2+corner**2)
            self.rad0.append(1.20*self.length*self.width/(8*np.pi)*r*efficiency)
        self.rad0=np.array(self.rad0)
        self.z=np.zeros(self.nm,complex); self.V=np.eye(self.nm); self.gamma=np.zeros(self.nm); self.wd=self.omega0.copy()
        self.last_damage=np.ones(nb); self.blocks=0; self.total_cracks=0; self.released=0.
        self.tail=np.zeros((128,2)); self.tune(BLOCK,True)

    def tune(self,n,force=False):
        changed=float(np.max(np.abs(self.damage-self.last_damage)))
        if not force and self.blocks%5!=0 and changed<.43 and n==self.n:return
        if not force and changed<.012 and n==self.n:return
        q=self.V@(self.z.imag/self.wd); v=self.V@(self.z.real-self.gamma*self.z.imag/self.wd)
        # Residual 6% stiffness models the surrounding support/remaining
        # bridges. This is not a free separated fragment simulation.
        K=np.diag(self.omega0**2)-.94*(self.bonds.T@(self.damage[:,None]*self.bonds))
        vals,V=np.linalg.eigh(K); w=np.sqrt(np.maximum(vals,(2*np.pi*30)**2))
        self.V=V; self.gamma=7.+w*(self.mat.loss*.5+.011*np.mean(self.damage))+.00000010*w*w
        self.gamma=np.minimum(self.gamma,.35*w); self.wd=np.sqrt(w*w-self.gamma*self.gamma)
        self.z=V.T@v+(self.gamma+1j*self.wd)*(V.T@q)
        self.last_damage=self.damage.copy(); self.n=n
        pole=-self.gamma+1j*self.wd; self.step=np.exp(pole/RATE); self.B=np.expm1(pole/RATE)/pole
        self.powers=np.exp(pole[:,None]*np.arange(n+1)[None,:]/RATE)
        self.vfactor=1+1j*self.gamma/self.wd
        self.free=self.vfactor*(self.step-1)*RATE
        # Radiation phase is an approximate fixed directional readout.
        self.rad=(self.rad0@V).real
        h=np.empty((self.nm,n)); h[:,0]=(self.vfactor*self.B).real*RATE
        h[:,1:]=(self.free[:,None]*self.B[:,None]*self.powers[:,:n-1]).real
        self.fftlen=1<<(2*n-2).bit_length()
        self.H=np.fft.rfft(h,self.fftlen,axis=1)

    def port(self,x,y):
        return self.massnorm*np.sin(self.mx*x)*np.sin(self.my*y)

    def fractures(self,stress,regen,branch,x,dt):
        """Return actual bond failures and released strain energy in joules.

        Hertz-derived far-field tensile stress in Pa, flaw-dependent Griffith
        threshold, stress transfer to neighbors and subcritical hazard.
        Artificial regrowth supplies the energy to restore bonds.
        """
        self.damage*=math.exp(-max(0.,regen)*dt)
        self.tip*=math.exp(-dt/.006)
        self.refractory=np.maximum(0.,self.refractory-dt)
        # Broad bending stress + localized contact tensile field.
        spread=np.exp(-((self.mid[:,0]-x)/.29)**2-((self.mid[:,1]-.53)/.37)**2)
        orientation=.78+.22*np.abs(self.direction[:,0])
        external=stress*(.39+.76*spread)*orientation
        crit=self.threshold/np.sqrt(1.+1.6*self.damage)
        local=external*(1.+self.tip)
        ratio=local/crit
        active=(self.damage<.83)&(self.refractory<=0.)
        # Subcritical stress corrosion: cumulative hazard in state, seeded
        # structural disorder. Zero load produces exactly zero fracture.
        self.fatigue-=dt*2.8*np.minimum(1.15,np.maximum(0.,ratio))**13*active
        events=[]
        for _ in range(5):
            local=external*(1.+self.tip); ratio=local/crit
            eligible=active & ((ratio>=1.)|((self.fatigue<=0.)&(ratio>.53)))
            if not np.any(eligible):break
            score=np.where(eligible,ratio,-1.); i=int(np.argmax(score)); active[i]=False
            old=self.damage[i]; dd=min(1.-old,.42+.28*min(1.8,ratio[i])+.12*self.rng.rand())
            # Scalar elastic energy reservoir minus new fracture-surface work.
            u=.5*local[i]**2/self.mat.E*self.vol*dd
            cost=self.Gc*self.seg[i]*self.thick*dd
            self.fatigue[i]=self.rng.exponential()
            if u<=cost:continue
            self.damage[i]=old+dd; self.refractory[i]=.006+.016*self.rng.rand()
            release=u-cost
            events.append((i,release))
            self.total_cracks+=1; self.released+=release
            adj=self.adj[i]; self.tip[adj]=np.minimum(2.,self.tip[adj]+branch*dd*2.7*self.weights[i])
        return events

    def render(self,force,stress,params,position,sign):
        n=len(force); self.blocks+=1; self.tune(n)
        # F is a field of generalized forces in the original fixed basis.
        # A mostly edge-on collision gives small out-of-plane coupling.
        pos=float(np.mean(position)); F=force[:,None]*(sign*.00125*self.port(pos,.49))[None,:]
        direct=np.zeros((n+128,2)); direct[:128]+=self.tail
        count=0; energy=0.
        # Event time follows the strongest instantaneous stress in each tick;
        # branches are staggered by finite crack front transit time.
        for begin in range(0,n,TICK):
            end=min(n,begin+TICK); segment=stress[begin:end]; at=begin+int(np.argmax(segment))
            events=self.fractures(float(stress[at]),float(params['regen'][at]),float(params['branch'][at]),float(position[at]),(end-begin)/RATE)
            for j,(i,U) in enumerate(events):
                start=min(n-1,at+j*max(1,int(self.seg[i]/self.crack_speed*RATE)))
                count+=1; energy+=U
                # Released strain energy drives a local bending moment. A
                # small resolved mechanical fraction enters the plate modes.
                J=math.sqrt(2.*U*2.2e-5)*self.moment[i]*sign
                F[start]+=J*RATE
                # Acoustic emission from finite-speed subcrack fronts. The
                # differentiated smooth moment pulse has zero static pressure.
                # Its energy is scaled in Pa^2*s from radiated energy at 1 m.
                # These pulses are constructed afresh, not read or looped.
                branches=2+int(params['branch'][at]*3)
                fractions=self.rng.dirichlet(np.ones(branches)*1.4)
                patch=np.clip((self.mid[i,0]-.2)/.6,0.,1.)
                pan=np.array([1-patch,patch]); arrival=0
                for fraction in fractions:
                    span=self.seg[i]/self.crack_speed*RATE
                    width=max(.80,min(6.5,span*(.45+2.1*self.rng.rand())))
                    t=np.arange(max(6,int(math.ceil(7*width))))-3*width
                    pulse=-(t/width)*np.exp(-.5*(t/width)**2)
                    pulse-=pulse.mean(); pulse/=max(1e-12,np.linalg.norm(pulse))
                    amp=math.sqrt(U*fraction*2.5e-4*1.20*SOUND_SPEED*RATE/(4*np.pi))
                    offset=start+arrival; length=min(len(pulse),len(direct)-offset)
                    if length>0:direct[offset:offset+length]+=sign*amp*pulse[:length,None]*pan[None,:]
                    arrival+=max(1,int(span*(.8+3*self.rng.rand())))
        self.tail=direct[n:].copy()
        # Exact sample-held force response, convolution kernels are analytic
        # Green functions of the CURRENT stiffness matrix, not source audio.
        drive=(F@self.V).T
        free=(self.rad@(self.free[:,None]*self.z[:,None]*self.powers[:,:n]).real).T
        X=np.fft.rfft(drive,self.fftlen,axis=1)
        out=free+np.fft.irfft(self.rad@(X*self.H),self.fftlen,axis=1)[:,:n].T
        self.z=self.z*self.powers[:,n]+self.B*np.sum(drive*self.powers[:,n-1::-1],axis=1)
        return out,direct[:n],count,energy

class Cleavage:
    def __init__(self,material='Soda lime',shape_a='Pane',shape_b='Shard',room='Studio',seed=2607):
        self.a=GlassPlate(material,shape_a,seed,.47); self.b=GlassPlate(material,shape_b,seed+1,-.61)
        self.mat=GLASS[material]; self.scene=AcousticPath([self.a,self.b],RATE,ListeningScene(room,.85,9.))
        self.ceiling=StereoCeiling(RATE); self.params=DEFAULT.copy(); self.phase=0.; self.travel=0.; self.lastF=0.
        self.metrics={}; self.snapshot=(self.a.damage.copy(),self.b.damage.copy()); self.edges=self.a.edges; self.nodes=self.a.nodes
        self.last_audio=np.zeros(2)

    def render(self,n,controls):
        p={k:np.linspace(self.params[k],float(controls.get(k,self.params[k])),n+1)[1:] for k in DEFAULT}
        self.params={k:float(v[-1]) for k,v in p.items()}
        phase=self.phase+np.cumsum(p['rate'])/RATE; self.phase=float(phase[-1]%1.)
        # Load is a dimensionless actuator setting, 1 = 20 micrometres.
        # A positive indentation has Hertz force; negative is separation.
        delta=np.maximum(0.,(p['load']+p['depth']*np.sin(2*np.pi*phase))*20e-6)*np.clip(p['gate'],0,1)
        Eeff=self.mat.E/(2*(1-self.mat.nu**2)); R=.010
        force=(4./3.)*Eeff*math.sqrt(R)*delta**1.5
        # p0 = (2E*/pi)*sqrt(delta/R), no singularity at separation.
        pressure=2*Eeff/np.pi*np.sqrt(delta/R)
        # Representative tensile fraction at the mesoscale flaws, not the
        # full Hertz peak. Dynamic contact spot shifts with slow sweep.
        stress=.049*pressure
        travel=self.travel+np.cumsum(.23+.018*p['rate'])/RATE; self.travel=float(travel[-1]%1.)
        pos=np.clip(p['position']+.33*p['sweep']*np.sin(2*np.pi*travel),.08,.92)
        aa,ca,na,ea=self.a.render(force,stress,p,pos,1.)
        bb,cb,nb,eb=self.b.render(force,stress*.91,p,1.-pos,-1.)
        src=np.zeros((n,5)); src[:,:2]=aa*p['ring'][:,None]+ca*p['crack'][:,None]
        src[:,2:4]=bb*p['ring'][:,None]+cb*p['crack'][:,None]
        # Direct compact dipole approximation: a changing contact force
        # accelerates the surrounding air. Static pressure radiates nothing.
        df=np.diff(np.r_[self.lastF,force]); self.lastF=float(force[-1])
        src[:,4]=.004*RATE*df/(4*np.pi*SOUND_SPEED)
        y=self.scene.render(src)*p['volume'][:,None]*1.35
        y=self.ceiling.process(y); y=.96*np.tanh(y/.96)
        if not np.isfinite(y).all():raise FloatingPointError('Nonfinite fracture field')
        self.metrics=dict(force=float(np.max(force)),stress=float(np.max(stress))*1e-6,events=(na+nb)*RATE/n,
                          total=self.a.total_cracks+self.b.total_cracks,damageA=float(np.mean(self.a.damage)),damageB=float(np.mean(self.b.damage)),
                          released=self.a.released+self.b.released,massA=self.a.mass,massB=self.b.mass,peak=float(np.max(np.abs(y))))
        self.snapshot=(self.a.damage.copy(),self.b.damage.copy())
        return np.rint(y*32767).astype('<i2')

def demo(path,seconds=13.2):
    e=Cleavage(); t0=time.monotonic(); keys=[
        (0.,dict(gate=0.,load=.40,rate=1.1,depth=.32,regen=.85,branch=.50,ring=.71,crack=.90,volume=.81)),
        (.22,dict(gate=1.)),(1.4,dict(load=.82,rate=2.5,depth=.43)),
        (2.8,dict(load=.90,rate=9.5,regen=2.1,branch=.87,sweep=.50)),
        (4.1,dict(load=.75,rate=24.,depth=.53,regen=4.2,ring=.56)),
        (5.5,dict(load=.64,rate=120.,depth=.53,regen=3.6,branch=.56,ring=.74)),
        (7.1,dict(load=.52,rate=390.,depth=.54,regen=5.1,ring=.70)),
        (8.4,dict(load=1.03,rate=48.,depth=.28,regen=7.8,branch=1.,ring=.32,crack=1.)),
        (9.8,dict(load=.89,rate=0.,depth=0.,regen=6.5,sweep=.93,ring=.44)),
        (11.,dict(load=1.24,rate=4.,depth=.48,regen=0.,branch=1.,ring=.83)),
        (12.1,dict(load=0.,gate=0.,depth=0.)),(13.2,dict(gate=0.))]
    k0=DEFAULT.copy(); full=[]
    for t,d in keys:k0.update(d);full.append((t,k0.copy()))
    times=[t for t,_ in full]; out=[]
    with wave.open(path,'wb') as w:
        w.setparams((2,2,RATE,0,'NONE','not compressed'))
        for start in range(0,int(seconds*RATE),BLOCK):
            n=min(BLOCK,int(seconds*RATE)-start); t=(start+n)/RATE
            i=min(len(full)-2,max(0,int(np.searchsorted(times,t)-1))); ta,a=full[i];tb,b=full[i+1]
            s=smoothstep(min(1.,max(0.,(t-ta)/(tb-ta))))
            p={k:a[k]+(b[k]-a[k])*s for k in DEFAULT}
            pcm=e.render(n,p); w.writeframesraw(pcm.tobytes())
            if start%RATE==0:print('%.1fs'%t, {k:round(e.metrics[k],3) for k in ('events','total','damageA','damageB','peak')},flush=True)
    print('Rendered %.2fs in %.2fs; %d cracks'%(seconds,time.monotonic()-t0,e.metrics['total']))


# ---------------------------------------------------------------------------
# Pythonista live performance surface. Audio is produced in short blocks on
# a worker, with a native AVAudioEngine queue; the touch UI never renders DSP.
# ---------------------------------------------------------------------------
class Live(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True)
        self.controls=DEFAULT.copy(); self.config=('Soda lime','Pane','Shard','Studio')
        self.stop_event=threading.Event(); self.status='Starting audio'; self.metrics={}
        self.commands=queue.Queue(); self.recording=False; self.record_path=None; self.picture=None
    def run(self):
        out=writer=engine=config=None
        try:
            while not self.stop_event.is_set():
                if config!=self.config:
                    config=self.config; self.status='Building fracture network'
                    if out:out.close();out=None
                    engine=Cleavage(*config); out=NativeOutput(RATE,BLOCK)
                    for _ in range(4):out.write(engine.render(BLOCK,self.controls.copy()))
                    out.start(); self.status='Live'
                while True:
                    try:cmd=self.commands.get_nowait()
                    except queue.Empty:break
                    if cmd=='fresh':
                        engine=Cleavage(*config)
                    elif cmd=='record' and writer is None:
                        directory=os.path.expanduser('~/Documents');os.makedirs(directory,exist_ok=True)
                        self.record_path=os.path.join(directory,'Cleavage-'+time.strftime('%Y%m%d-%H%M%S')+'.wav')
                        writer=wave.open(self.record_path,'wb');writer.setparams((2,2,RATE,0,'NONE','not compressed'));self.recording=True
                    elif cmd=='finish' and writer is not None:
                        writer.close();writer=None;self.recording=False
                if out.queued_frames()<4*BLOCK:
                    pcm=engine.render(BLOCK,self.controls.copy());out.write(pcm)
                    self.metrics=engine.metrics.copy();self.picture=(engine.nodes,engine.edges,engine.snapshot)
                    if writer:writer.writeframesraw(pcm.tobytes())
                else:time.sleep(.002)
        except Exception as exc:self.status='Audio: '+str(exc)
        finally:
            if writer:writer.close()
            self.recording=False
            if out:out.close()


def main():
    import ui, dialogs
    BG='#10151f'; PANEL='#192536'; GRID='#344659'; INK='#e5f1ff'; MUTED='#8da4bb'; ACCENT='#9fe9ff'; HOT='#ffc18c'
    class FracturePad(ui.View):
        def __init__(self,owner):
            super().__init__();self.owner=owner;self.background_color=PANEL;self.corner_radius=13
        def draw(self):
            w,h=self.width,self.height
            # Mesh shows the actual stiffness-bond damage, not a decorative
            # animation. The two windows correspond to the two glass bodies.
            state=self.owner.live.picture
            if state is not None:
                nodes,edges,damages=state
                gap=18; bw=(w-3*gap)/2; top=27; bh=max(24,h-64)
                for b in range(2):
                    ox=gap+b*(bw+gap); oy=top
                    xy=nodes*np.array([bw,bh])+np.array([ox,oy])
                    ui.draw_string('A' if b==0 else 'B',(ox,8,bw,16),font=('Menlo',10),color=MUTED)
                    for i,(u,v) in enumerate(edges):
                        a,c=xy[u],xy[v]; d=float(damages[b][i]); path=ui.Path()
                        if d>.20:
                            mid=(a+c)*.5; perp=np.array([-(c-a)[1],(c-a)[0]])*.34
                            path.move_to(*(mid-perp));path.line_to(*(mid+perp));path.line_width=1.+1.4*d
                            ui.set_color((.50+.45*d,.72-.18*d,.92-.48*d,.35+.55*d))
                        else:
                            path.move_to(*a);path.line_to(*c);path.line_width=.5;ui.set_color(GRID)
                        path.stroke()
            c=self.owner.live.controls; x=w*math.log1p(c['rate']/.5)/math.log1p(650./.5);y=h*(1.-c['load']/1.45)
            x=min(w-9,max(9,x));y=min(h-9,max(9,y));ui.set_color(HOT if c['gate']>.5 else MUTED)
            line=ui.Path();line.move_to(x,0);line.line_to(x,h);line.move_to(0,y);line.line_to(w,y);line.line_width=.6;line.stroke()
            ui.Path.oval(x-6,y-6,12,12).stroke()
            ui.draw_string('↑ LOAD',(8,h-23,w-16,18),font=('Menlo',10),color=ACCENT)
            ui.draw_string('CYCLE RATE  →',(8,h-23,w-16,18),font=('Menlo',10),color=ACCENT,alignment=ui.ALIGN_RIGHT)
        def move(self,t):
            x=max(0.,min(1.,t.location[0]/max(1.,self.width))); y=max(0.,min(1.,t.location[1]/max(1.,self.height)))
            self.owner.set_value('rate',.5*math.expm1(x*math.log1p(650./.5)))
            self.owner.set_value('load',1.45*(1.-y));self.owner.live.controls['gate']=1.;self.set_needs_display()
        def touch_began(self,t):self.move(t)
        def touch_moved(self,t):self.move(t)
        def touch_ended(self,t):
            if not self.owner.hold:self.owner.live.controls['gate']=0.
            self.set_needs_display()
        def touch_cancelled(self,t):self.touch_ended(t)
    class Instrument(ui.View):
        def __init__(self):
            super().__init__();self.name='CLEAVAGE';self.background_color=BG;self.live=Live();self.hold=False;self.rows={}
            self.titlelabel=ui.Label(text='C L E A V A G E',font=('AvenirNext-DemiBold',26),text_color=ACCENT);self.add_subview(self.titlelabel)
            self.sub=ui.Label(text='Glass × glass   /   regenerative fracture',font=('AvenirNext-Regular',13),text_color=MUTED);self.add_subview(self.sub)
            self.status=ui.Label(font=('Menlo',10),text_color=INK,number_of_lines=3);self.add_subview(self.status)
            self.pad=FracturePad(self);self.add_subview(self.pad)
            self.buttons=[]
            for title,action in [('Hold',self.toggle),('Regimes',self.preset),('Record',self.record),('Fresh',self.fresh),('×',self.exit)]:
                b=ui.Button(title=title,tint_color=ACCENT,background_color=PANEL,corner_radius=8,font=('AvenirNext-Medium',13));b.action=action;self.add_subview(b);self.buttons.append(b)
            self.scroll=ui.ScrollView();self.add_subview(self.scroll);self.selectors=[]
            for i,(title,values) in enumerate([('Soda lime',list(GLASS)),('Pane',list(SHAPES)),('Shard',list(SHAPES)),('Studio',list(ROOMS))]):
                b=ui.Button(title=title,tint_color=ACCENT,background_color=PANEL,corner_radius=7,font=('AvenirNext-Medium',12));b.action=self.choose(i,values);self.scroll.add_subview(b);self.selectors.append(b)
            specs=[('load','Load · indentation / 20 µm',0.,1.45,False),('rate','Cycle rate · Hz',0.,650.,True),('depth','Indentation modulation',0.,.90,False),('regen','Regeneration · s⁻¹',0.,9.,False),('branch','Crack tip coupling',0.,1.,False),('sweep','Contact travel',0.,1.,False),('position','Contact position',.12,.88,False),('crack','Acoustic emission',0.,1.,False),('ring','Plate radiation',0.,1.,False),('volume','Output',0.,1.,False)]
            for key,title,lo,hi,log in specs:
                label=ui.Label(font=('AvenirNext-Medium',14),text_color=INK);slider=ui.Slider();slider.tint_color=ACCENT
                self.scroll.add_subview(label);self.scroll.add_subview(slider);self.rows[key]=(label,slider,title,lo,hi,log)
                def changed(sender,k=key):
                    _,_,_,l,h,g=self.rows[k];v=l+.5*math.expm1(sender.value*math.log1p((h-l)/.5)) if g else l+(h-l)*sender.value
                    self.set_value(k,v);self.pad.set_needs_display()
                slider.action=changed;self.set_value(key,DEFAULT[key])
            self.live.start();self.update_interval=.12
        def set_value(self,key,value):
            if key not in self.rows:return
            label,s,title,l,h,g=self.rows[key];v=max(l,min(h,float(value)));self.live.controls[key]=v
            s.value=math.log1p((v-l)/.5)/math.log1p((h-l)/.5) if g else (v-l)/(h-l)
            label.text='%s    %.3g'%(title,v)
        def choose(self,i,values):
            def action(sender):
                val=dialogs.list_dialog(['Glass composition','Body A','Body B','Acoustic space'][i],values)
                if val and val!=self.live.config[i]:
                    c=list(self.live.config);c[i]=val;self.live.config=tuple(c);sender.title=val
            return action
        def toggle(self,sender):
            self.hold=not self.hold;self.live.controls['gate']=float(self.hold);sender.title='Release' if self.hold else 'Hold';self.pad.set_needs_display()
        def record(self,sender):self.live.commands.put('finish' if self.live.recording else 'record')
        def fresh(self,sender):self.live.commands.put('fresh')
        def exit(self,sender):self.close()
        def preset(self,sender):
            name=dialogs.list_dialog('Fracture regime',list(PRESETS))
            if name:
                for k,v in PRESETS[name].items():self.set_value(k,v)
                self.pad.set_needs_display()
        def layout(self):
            w,h=self.width,self.height;ph=min(225,max(105,h*.27));
            self.titlelabel.frame=(16,8,w-32,35);self.sub.frame=(17,43,w-34,20);self.status.frame=(16,66,w-32,43);self.pad.frame=(14,113,w-28,ph)
            y=120+ph
            for i,b in enumerate(self.buttons):b.frame=(14+i*(w-24)/5,y,(w-43)/5,36)
            self.scroll.frame=(0,y+43,w,max(40,h-y-43))
            for i,b in enumerate(self.selectors):b.frame=(14+i*(w-24)/4,4,(w-42)/4,35)
            for i,(label,s,_,_,_,_) in enumerate(self.rows.values()):label.frame=(18,48+i*59,w-36,23);s.frame=(18,71+i*59,w-36,28)
            self.scroll.content_size=(w,59+len(self.rows)*59)
        def update(self):
            m=self.live.metrics
            if self.live.status=='Live':
                self.status.text='%.0f N  /  %.1f MPa    %d fractures/s\nDamage A %.0f%%  B %.0f%%  |  %d total\n%.3f kg / %.3f kg'%(m.get('force',0),m.get('stress',0),m.get('events',0),100*m.get('damageA',0),100*m.get('damageB',0),m.get('total',0),m.get('massA',0),m.get('massB',0))
            else:self.status.text=self.live.status
            self.buttons[2].title='Stop rec' if self.live.recording else 'Record'
            self.pad.set_needs_display()
        def will_close(self):self.live.stop_event.set()
    Instrument().present('fullscreen',hide_title_bar=True)

if __name__=='__main__':
    import sys
    if len(sys.argv)>2 and sys.argv[1]=='--demo':demo(sys.argv[2])
    else:main()