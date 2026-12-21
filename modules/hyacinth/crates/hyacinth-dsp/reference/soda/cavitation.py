# -*- coding: utf-8 -*-
"""CAVITATION / a nonlinear two-fluid bubble instrument.
Pythonista 3: run this file. Desktop: python cavitation.py --demo demo.wav
NumPy is the only nonstandard DSP dependency. Pythonista ui/objc_util supply
live touch controls and AVAudioEngine playback. No samples or source buffers.

Reduced-order model, not computational fluid dynamics: each entrained gas
bubble evolves a regularized Rayleigh-Plesset radial equation. Vapor cavity
birth, breakup, and coalescence are mesoscale population approximations.
Acoustic coupling uses a compact, delayed monopole approximation; numerical
radius bounds and loss terms regularize unresolved violent collapse. The
external pressure actuator is continuously powered, including in Hold mode.
"""
from collections import namedtuple
from contextlib import contextmanager
import ctypes, math, os, queue, threading, time, wave
import numpy as np

RATE = 48000
BLOCK = 480
P0 = 101325.0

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





# Representative room-temperature liquid properties, SI units.
Liquid = namedtuple('Liquid', 'rho mu sigma vapor c')
LIQUIDS = {
    'Water': Liquid(998., .00100, .0728, 2340., 1482.),
    'Seawater': Liquid(1025., .00108, .0740, 2280., 1522.),
    'Glycerol mix': Liquid(1155., .025, .066, 1050., 1700.),
    'Silicone oil': Liquid(950., .048, .0205, 25., 1000.),
}
DEFAULT = dict(rate=32., depth=42., bias=101., flow=5., radius=4.4,
               spread=.64, coupling=.55, cavities=.45, turbulence=.46,
               viscosity=1., gas=.65, mix=.8, volume=.68, gate=0.)
PRESETS = {
    'Pearl': dict(rate=2.6, depth=61., bias=55., flow=4.6, radius=3.1,
                  spread=.85, coupling=.22, cavities=.36, turbulence=.33, gas=.40),
    'Jet organ': dict(rate=164., depth=56., bias=100., flow=5., radius=8.5,
                      spread=.36, coupling=.66, cavities=.30, turbulence=.17, gas=.83),
    'Cavitation': dict(rate=43., depth=102., bias=71., flow=12., radius=3.6,
                       spread=.90, coupling=.76, cavities=.95, turbulence=.78, gas=.45),
    'Submarine': dict(rate=85., depth=62., bias=123., flow=3.7, radius=15.,
                      spread=.40, coupling=.79, cavities=.18, turbulence=.25, gas=.95),
    'Cloud chorus': dict(rate=285., depth=87., bias=83., flow=8., radius=5.2,
                         spread=.71, coupling=.90, cavities=.70, turbulence=.45, gas=.65),
    'Free boil': dict(rate=0., depth=0., bias=42., flow=15., radius=5.8,
                      spread=.89, coupling=.85, cavities=1., turbulence=1., gas=.38),
}


def smoothstep(x):
    x=max(0.,min(1.,float(x))); return x*x*(3.-2.*x)


class Bubble:
    """One spherical bubble, y=(R/R0)^2.5 and v=dy/dt.

    The change of variable removes the quadratic radial inertia term from RP.
    For gas pressure Pg0 (R0/R)^(3*kappa), kappa=1.4, the equation becomes
    y''=2.5/(rho R0^2) [Pg0*y^-1.48 + (Pv-P)*y^.2 - S*y^-.2]
         - (4*mu/(rho R0^2)*y^-.8 + radiation/thermal loss)*y'.
    Time integration is semi-implicit, with adaptive subdivision in rapidly
    compressed states. Bounds and restitution regularize unresolved events.
    """
    def __init__(self, liquid, group, scale, vapor=False):
        self.liquid=liquid; self.group=group; self.scale=scale; self.vapor=vapor
        self.active=not vapor; self.y=1.; self.v=0.; self.radius=.004
        self.target=self.radius; self.pressure=0.; self.fade=0. if vapor else 1.
        self.life=0.; self.collapses=0; self.peak_radius=0.; self.ready=False
        self.last_volume_velocity=0.; self.energy=0.; self.cooldown=0.; self.in_collapse=False
        self.derived(1.)

    def derived(self, viscosity):
        l=self.liquid; r=self.radius
        self.S=2.*l.sigma/r; self.pg=P0-l.vapor+self.S
        self.coef=2.5/(l.rho*r*r)
        self.visc=4.*l.mu*viscosity/(l.rho*r*r)
        self.omega=math.sqrt((4.2*self.pg-self.S)/(l.rho*r*r))
        # Low-amplitude monopole radiation resistance and effective thermal loss.
        self.loss=.026*self.omega+self.omega*self.omega*r/l.c
        self.rad=l.rho*r**3/.16

    def retune(self, target, viscosity, n):
        self.target=max(.00090,min(.024,float(target)))
        if not self.ready:
            self.radius=self.target; self.ready=True
        # Continuously adjust the gas inventory via a slow external actuator.
        # The normalized displacement and velocity state are never reset here.
        amount=1.-math.exp(-n/(RATE*.11)); self.radius+=(self.target-self.radius)*amount
        self.derived(viscosity)

    def spawn(self, rng, local_pressure):
        self.active=True; self.fade=0.; self.life=0.; self.cooldown=.018
        # A coarse vapor cavity, seeded with a little noncondensable gas.
        self.y=.58+rng.random()*.35; self.v=180.+rng.random()*240.
        self.last_volume_velocity=0.; self.pressure=0.; self.peak_radius=0.; self.in_collapse=False

    def render(self, pressure, couple, n, gate):
        """Advance the actual radial state and radiate d²V/dt². No wave table."""
        if not self.active and self.fade<=0.:
            self.pressure=0.;self.cooldown=max(0.,self.cooldown-n/RATE);return np.zeros(n),0
        y=self.y; v=self.v; coef=self.coef; pg=self.pg; S=self.S
        pv=self.liquid.vapor; visc=self.visc; loss=self.loss; rad=self.rad
        dt=1./RATE; f=self.fade; active=self.active; vapor=self.vapor
        # Vapor nuclei contain less permanent gas than the entrained bubbles.
        if vapor: pg*=.17
        # A vapor seed's smaller gas mass is physical; the radius bound is not.
        # The floor is imposed at 0.36R0 for vapor, 0.48R0 for gas bubbles.
        floor=.080 if vapor else .160
        y_max=13.5 if vapor else 9.0
        radiated=np.empty(n); prev=self.last_volume_velocity; collapses=0
        p=pressure+couple; life=self.life; cooldown=self.cooldown
        ev_energy=0.; peakr=self.peak_radius; latched=self.in_collapse
        # Coupling is evaluated by the cloud at the previous microblock; each
        # element below is the current local driving pressure in Pa.
        for i,pp in enumerate(p):
            pp=float(pp)
            # Higher stiffness at small radius requires smaller time steps.
            stiff=self.omega*dt*(1. if y>=1. else y**-1.22)
            steps=1 if stiff<.58 else (2 if stiff<1.16 else 4)
            h=dt/steps
            for _ in range(steps):
                # y^.2 also yields all powers needed by the surface/inertia term.
                y02=y**.2
                a=coef*(pg*y**-1.48+(pv-pp)*y02-S/y02)
                d=loss+visc/(y02*y02*y02*y02)
                v=(v+h*a)/(1.+h*d)
                yn=y+h*v
                if yn<floor:
                    # Resolve only the band-limited impulse from the last
                    # stage of collapse; kinetic energy not radiated is lost.
                    if v<0.:
                        ev_energy+=v*v
                        v=-v*(.19 if vapor else .40)
                        if not latched:collapses+=1
                        latched=True
                    yn=floor+(floor-yn)*.035
                elif yn>y_max:
                    if v>0.:v*=-.22
                    yn=y_max
                y=max(floor,min(y_max,yn))
                if y>1.35*floor:latched=False
            if active:f=min(1.,f+dt*650.)
            else:f=max(0.,f-dt*500.)
            # V = 4*pi/3 * R0^3 * y^1.2; (1/(4*pi))*Vdot =
            # .4 * R0^3 * y^.2 * ydot. Its discrete derivative is a
            # sample-averaged acceleration (finite-bandwidth pressure).
            vv=.4*y**.2*v
            radiated[i]=rad*(vv-prev)*RATE*f
            prev=vv
            if y>peakr:peakr=y
        self.y=y;self.v=v;self.fade=f;self.last_volume_velocity=prev
        self.life=life+n*dt;self.cooldown=max(0.,cooldown-n*dt)
        self.collapses+=collapses;self.peak_radius=peakr;self.energy+=ev_energy;self.in_collapse=latched
        self.pressure=float(radiated[-1]);return radiated,collapses


class WaterPath:
    """Two compact sources, propagation delay, fluid/surface listening modes.
    Simplified hydrophone or pressure-release surface listening, not CFD.
    The surface signal uses a low-pass transmission approximation and reduced
    amplitude. Reflections are short analytic paths, not impulse recordings.
    """
    def __init__(self, mode, liquids):
        self.mode=mode;self.buf=np.zeros((2048,2));self.ptr=0
        self.prev=np.zeros(2);self.hp=np.zeros(2)
        c=sum(l.c for l in liquids)*.5 if mode=='Hydrophone' else 343.
        self.delays=np.rint(RATE*np.array([[.46,.64],[.68,.45]])/c).astype(int)
        self.echo=np.rint(RATE*np.array([[1.7,2.3],[2.7,1.9]])/c).astype(int)
    def render(self, src, mix):
        n=len(src); idx=(self.ptr+np.arange(n))%len(self.buf)
        self.buf[idx]=src
        y=np.zeros((n,2))
        for ear in range(2):
            for group in range(2):
                g=.88 if ear==group else .53
                a=self.buf[(idx-self.delays[ear,group])%len(self.buf),group]
                b=self.buf[(idx-self.echo[ear,group])%len(self.buf),group]
                y[:,ear]+=g*a+(.17*mix)*b
        self.ptr=(self.ptr+n)%len(self.buf)
        # Analytic high/low-pass filters applied at the listening point, with
        # persistent state. Fluid-interface transmission rolls off highs.
        # First-order IIR via convolution of exponential response (FFT).
        for ear in range(2):
            x=y[:,ear].copy(); a=math.exp(-2.*math.pi*(7200. if self.mode=='Hydrophone' else 3400.)/RATE)
            ap=a**np.arange(n); size=1<<(2*n-1).bit_length()
            z=np.fft.irfft(np.fft.rfft(x,size)*np.fft.rfft((1.-a)*ap,size),size)[:n]+self.prev[ear]*a*ap
            self.prev[ear]=z[-1]
            h=math.exp(-2.*math.pi*24./RATE); hp=h**np.arange(n)
            dc=np.fft.irfft(np.fft.rfft(z,size)*np.fft.rfft((1.-h)*hp,size),size)[:n]+self.hp[ear]*h*hp
            self.hp[ear]=dc[-1];y[:,ear]=z-dc
        return y*(.64 if self.mode=='Surface' else 1.)


class Cavitation:
    def __init__(self, liquid_a='Water', liquid_b='Water', listener='Hydrophone', seed=7281):
        self.liquids=(LIQUIDS[liquid_a],LIQUIDS[liquid_b]);self.rng=np.random.RandomState(seed)
        # Four slots per cloud: two permanent entrained bubbles, two vapor
        # cavities. Different size ratios give multiple fluid resonances.
        ratios=(.66,1.31,.39,.92,.83,1.62,.51,1.07)
        self.bubbles=[Bubble(self.liquids[i//4],i//4,r,i%4>=2) for i,r in enumerate(ratios)]
        self.path=WaterPath(listener,self.liquids);self.ceiling=StereoCeiling(RATE)
        self.params=DEFAULT.copy();self.phase=0.;self.turb=np.zeros(8);self.prev_couple=np.zeros((8,12))
        self.metrics={};self.snapshot=[];self.births=0;self.splits=0;self.merges=0
        self.sample_index=0

    def render_float(self,n,controls):
        p={k:np.linspace(self.params[k],float(controls.get(k,self.params[k])),n+1)[1:] for k in DEFAULT}
        self.params={k:float(v[-1]) for k,v in p.items()}
        phase=self.phase+np.cumsum(p['rate'])/RATE;self.phase=float(phase[-1]%1.)
        gate=np.clip(p['gate'],0,1);rate=p['rate']; flow=p['flow']
        depth=p['depth']*1000.;base=p['bias']*1000.;spread=self.params['spread'];coupling=self.params['coupling']
        # Opposing jets: Bernoulli pressure reduction and antisymmetric
        # pressure modulation as the interface moves. Flow supplies turbulence.
        local=[]
        for group,l in enumerate(self.liquids):
            q=.5*l.rho*flow**2
            ph=2*np.pi*phase+group*.82
            periodic=np.sin(ph)+.14*np.sin(2*ph+.42)+.05*np.sin(3*ph-.18)
            pressure=P0+(base-P0)*gate - gate*(.48*q+depth*periodic)
            local.append(pressure)
        rad=self.params['radius']*.001;mu=self.params['viscosity']
        # Small-scale turbulence is a stochastic PRESSURE force, not an audio
        # noise layer. Its correlation time follows convective turnover U/R.
        # Each bubble has an independent forcing realization with memory.
        inputs=[]; count=0; born=0
        for i,b in enumerate(self.bubbles):
            r=rad*(1.+(b.scale-1.)*spread)
            b.retune(r,mu,n)
            l=b.liquid; q=.5*l.rho*flow**2
            fc=max(12.,min(3800.,float(np.mean(flow))/(6.*b.radius)))
            a=math.exp(-2*np.pi*fc/RATE); ap=a**np.arange(n)
            raw=self.rng.standard_normal(n); size=1<<(2*n-1).bit_length()
            turb=np.fft.irfft(np.fft.rfft(raw,size)*np.fft.rfft(math.sqrt(1.-a*a)*ap,size),size)[:n]+self.turb[i]*a*ap
            self.turb[i]=turb[-1]
            pressure=local[b.group]+gate*p['turbulence']*(.06*q+1800.)*turb
            pressure=np.maximum(-25000.,pressure)
            inputs.append(pressure)
            # Nucleation is linked to low absolute pressure; seeded vapor
            # cavities are allowed to grow, collapse, disappear and re-form.
            if b.vapor:
                rare=float(np.mean(np.clip((l.vapor+3500.-pressure)/21000.,0.,1.)))
                prob=1.-math.exp(-n/RATE*self.params['cavities']*155.*rare*float(np.mean(gate)))
                if not b.active and b.fade<=0 and b.cooldown<=0 and self.rng.random()<prob:
                    b.spawn(self.rng,float(pressure[0]));born+=1
                if b.active and (float(gate[-1])<.01 or b.life>1.2 or (b.life>.018 and b.y<.19 and float(np.mean(pressure))>l.vapor+28000.)):
                    b.active=False;b.cooldown=.035
            else:
                b.active=True
        self.births+=born
        # Audio microblocks for stable delayed mutual pressure. Delay is
        # 12 samples = .25ms (roughly 37cm in water); propagation is lumped.
        # Saturate unresolved near-field pressure to avoid explicit-coupling
        # instability, rather than clipping the generated waveform. Release also
        # fades out this driven-cloud coupling approximation: the passive
        # bubbles continue to ring down individually.
        output=np.zeros((n,2));all_rad=np.zeros((8,n));coll=0
        for start in range(0,n,12):
            end=min(n,start+12);nn=end-start
            old=self.prev_couple[:,:nn];sums=np.stack((old[:4].sum(axis=0),old[4:].sum(axis=0)))
            for i,b in enumerate(self.bubbles):
                # Source is pressure at .16m. The distance weighting and
                # soft saturation represent the finite size of the cloud.
                others=.26*(sums[b.group]-old[i])+.13*sums[1-b.group]
                cpress=coupling*gate[start:end]*20000.*np.tanh(others/20000.)
                signal,c=b.render(inputs[i][start:end],cpress,nn,gate[start:end]);coll+=c
                all_rad[i,start:end]=signal
            self.prev_couple=np.concatenate((self.prev_couple[:,nn:],all_rad[:,start:end]),axis=1)
        # Two-cloud population interaction at the slow timescale. Breakup and
        # coalescence conserve the nominal gas volume at the topology event;
        # the radius actuator gradually restores the selected size distribution.
        for group in range(2):
            a,b=self.bubbles[group*4:group*4+2];va,vb=self.bubbles[group*4+2:group*4+4]
            if float(gate[-1])>.05:
                for parent,child in ((va,vb),(vb,va)):
                    if parent.active and not child.active and child.fade<=0 and parent.y>7.5 and parent.cooldown<=0:
                        old_r=parent.radius;rr=old_r*2.**(-1./3.)
                        parent.radius=rr;child.radius=rr;child.y=parent.y;child.v=parent.v
                        child.active=True;child.fade=0.;child.life=0.;child.last_volume_velocity=.4*child.y**.2*child.v
                        parent.derived(mu);child.derived(mu);parent.cooldown=child.cooldown=.12;self.splits+=1
                if va.active and vb.active and va.cooldown<=0 and vb.cooldown<=0 and float(flow[-1])<7. and self.rng.random()<n/RATE*.45:
                    newr=(va.radius**3+vb.radius**3)**(1./3.)
                    actual=(va.radius**3*va.y**1.2+vb.radius**3*vb.y**1.2)**(1./3.)
                    va.radius=min(.024,newr);va.y=max(.08,min(13.5,(actual/va.radius)**2.5));va.v=.5*(va.v+vb.v)
                    va.last_volume_velocity=.4*va.y**.2*va.v;va.derived(mu);vb.active=False;vb.cooldown=.1;va.cooldown=.1;self.merges+=1
        # Relative gas/vapor balance adjusts the number-density contribution
        # at the listening point, not the dynamics. Coupling always uses all.
        for i,b in enumerate(self.bubbles):
            w=p['gas'] if not b.vapor else 1.-.72*p['gas']
            output[:,b.group]+=all_rad[i]*w
        # Fixed pressure-to-listening gain; no per-block normalization.
        gain=.00078*(4.4/np.maximum(1.,p['radius']))**.8
        y=self.path.render(output,float(p['mix'][-1]))*(gain*p['volume'])[:,None]
        y=self.ceiling.process(y);y=np.sign(y)*np.where(np.abs(y)<=.80,np.abs(y),.80+.16*np.tanh((np.abs(y)-.80)/.16))
        self.metrics=dict(bubbles=sum(b.active for b in self.bubbles), births=self.births,
            collapses=sum(b.collapses for b in self.bubbles),splits=self.splits,merges=self.merges,
            pressure=float(min(np.min(x) for x in inputs))/1000.,
            radius=1000.*max(b.radius*b.y**.4 for b in self.bubbles if b.active),
            peak=float(np.max(np.abs(y))),coupling=float(np.max(np.abs(self.prev_couple))))
        self.snapshot=[(b.group,1000.*b.radius*b.y**.4,b.active,b.vapor,b.fade,b.v) for b in self.bubbles]
        self.sample_index+=n
        if not np.isfinite(y).all():raise FloatingPointError('Nonfinite bubble field')
        return y

    def render(self,n,controls):
        return np.rint(self.render_float(n,controls)*32767).astype('<i2')


def demo(path, seconds=17.0):
    """Perform a continuous pressure trajectory; this is not the oscillator source."""
    e=Cavitation('Water','Water','Hydrophone'); t0=time.monotonic(); state=DEFAULT.copy()
    keys=[(0.,dict(PRESETS['Pearl'],gate=0.,volume=.88)),
          (.10,dict(gate=1.)),(2.65,dict(rate=4.3,bias=49.,depth=68.,flow=5.5)),
          (3.4,PRESETS['Jet organ']), (4.5,dict(rate=147.,depth=54.)),
          (5.9,dict(rate=210.,radius=7.,depth=71.,coupling=.83)),
          (6.7,PRESETS['Submarine']), (8.65,dict(rate=118.,depth=65.,radius=13.)),
          (9.4,PRESETS['Cavitation']), (11.25,dict(rate=27.,depth=111.,bias=65.,radius=4.0)),
          (12.0,PRESETS['Free boil']), (13.4,dict(flow=13.5,bias=55.,radius=6.2)),
          (14.15,PRESETS['Cloud chorus']), (15.55,dict(rate=415.,depth=72.,radius=4.7)),
          (16.1,dict(gate=0.,depth=0.,flow=0.)), (17.,dict(gate=0.))]
    full=[]
    for t,d in keys:state.update(d);full.append((t,state.copy()))
    times=np.array([a for a,_ in full]); peak=0.; sumsq=0.; count=0
    with wave.open(path,'wb') as w:
        w.setparams((2,2,RATE,0,'NONE','not compressed'))
        for start in range(0,int(seconds*RATE),BLOCK):
            n=min(BLOCK,int(seconds*RATE)-start);t=(start+n)/RATE
            i=min(len(full)-2,max(0,int(np.searchsorted(times,t)-1)));ta,a=full[i];tb,b=full[i+1]
            f=smoothstep((t-ta)/(tb-ta));p={k:a[k]+(b[k]-a[k])*f for k in DEFAULT}
            pcm=e.render(n,p);w.writeframesraw(pcm.tobytes());x=pcm.astype(float)/32768.
            peak=max(peak,float(np.max(np.abs(x))));sumsq+=float(np.sum(x*x));count+=x.size
            if start%(RATE*2)==0:print('%.1fs'%t, {k:round(v,2) for k,v in e.metrics.items()},flush=True)
    print('Rendered %.1fs in %.2fs | peak %.3f RMS %.3f | births %d collapses %d splits %d merges %d'%(
        seconds,time.monotonic()-t0,peak,math.sqrt(sumsq/count),e.births,sum(b.collapses for b in e.bubbles),e.splits,e.merges))


class Live(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True);self.controls=DEFAULT.copy();self.config=('Water','Water','Hydrophone')
        self.stop_event=threading.Event();self.commands=queue.Queue();self.metrics={};self.picture=[]
        self.status='Starting';self.recording=False;self.record_path=None;self.last_saved=None
        self.load=0.
    def run(self):
        out=writer=engine=config=None
        try:
            while not self.stop_event.is_set():
                if config!=self.config:
                    config=self.config;self.status='Initializing liquid'
                    if out:out.close();out=None
                    engine=Cavitation(*config);out=NativeOutput(RATE,BLOCK)
                    # 60ms queue accommodates some Pythonista scheduling jitter.
                    for _ in range(6):out.write(engine.render(BLOCK,self.controls.copy()))
                    out.start();self.status='Live'
                while True:
                    try:cmd=self.commands.get_nowait()
                    except queue.Empty:break
                    if cmd=='fresh':engine=Cavitation(*config)
                    elif cmd=='record' and writer is None:
                        folder=os.path.expanduser('~/Documents');os.makedirs(folder,exist_ok=True)
                        self.record_path=os.path.join(folder,'Cavitation-'+time.strftime('%Y%m%d-%H%M%S')+'.wav')
                        writer=wave.open(self.record_path,'wb');writer.setparams((2,2,RATE,0,'NONE','not compressed'));self.recording=True
                    elif cmd=='finish' and writer is not None:
                        writer.close();writer=None;self.recording=False;self.last_saved=self.record_path
                if out.queued_frames()<6*BLOCK:
                    t0=time.monotonic();pcm=engine.render(BLOCK,self.controls.copy());out.write(pcm)
                    self.load=.94*self.load+.06*(time.monotonic()-t0)*RATE/BLOCK
                    self.metrics=engine.metrics.copy();self.picture=engine.snapshot[:]
                    if writer:writer.writeframesraw(pcm.tobytes())
                else:time.sleep(.002)
        except Exception as exc:self.status='Audio: '+str(exc)
        finally:
            if writer:writer.close();self.last_saved=self.record_path
            self.recording=False
            if out:out.close()


def main():
    import ui, dialogs
    BG='#09151b';PANEL='#112a31';GRID='#28515a';INK='#e4f7ed';MUTED='#8db6b5';ACCENT='#90f2cf';HOT='#ffbd88'
    class BubblePad(ui.View):
        def __init__(self, owner):
            super().__init__();self.owner=owner;self.background_color=PANEL;self.corner_radius=13
        def draw(self):
            w,h=self.width,self.height; c=self.owner.live.controls
            # The circles reflect current simulated radii and radial velocity.
            for i,(group,r,active,vapor,fade,velocity) in enumerate(self.owner.live.picture):
                if not active and fade<.01:continue
                j=i%4;cx=w*(.20+.21*(j%2)+.42*group);cy=h*(.31+.32*(j//2))
                d=max(4.,min(h*.35,2.2*r));alpha=.18+.66*fade
                color=(.98,.65,.37,alpha) if vapor else (.35,.89,.77,alpha)
                ui.set_color(color);path=ui.Path.oval(cx-d/2,cy-d/2,d,d);path.line_width=1.6;path.stroke()
                if velocity<0 and vapor:
                    ui.set_color((.98,.65,.37,.15*fade));path.fill()
            x=w*math.log1p(c['rate']/.5)/math.log1p(1000./.5);y=h*(1.-c['depth']/140.)
            x=min(w-8,max(8,x));y=min(h-8,max(8,y));ui.set_color(HOT if c['gate']>.5 else MUTED)
            path=ui.Path();path.move_to(x,0);path.line_to(x,h);path.move_to(0,y);path.line_to(w,y);path.line_width=.65;path.stroke()
            ui.Path.oval(x-5,y-5,10,10).stroke()
            ui.draw_string('↑ PRESSURE SWING',(8,6,w-16,17),font=('Menlo',10),color=ACCENT)
            ui.draw_string('CYCLE RATE  →',(8,h-24,w-16,18),font=('Menlo',10),color=ACCENT,alignment=ui.ALIGN_RIGHT)
        def move(self,t):
            x=max(0.,min(1.,t.location[0]/max(1.,self.width))); y=max(0.,min(1.,t.location[1]/max(1.,self.height)))
            self.owner.set_value('rate',.5*math.expm1(x*math.log1p(1000./.5)))
            self.owner.set_value('depth',140.*(1.-y));self.owner.live.controls['gate']=1.;self.set_needs_display()
        def touch_began(self,t):self.move(t)
        def touch_moved(self,t):self.move(t)
        def touch_ended(self,t):
            if not self.owner.hold:self.owner.live.controls['gate']=0.
            self.set_needs_display()
        def touch_cancelled(self,t):self.touch_ended(t)
    class Instrument(ui.View):
        def __init__(self):
            super().__init__();self.name='CAVITATION';self.background_color=BG;self.live=Live();self.hold=False;self.rows={}
            self.titlelabel=ui.Label(text='C A V I T A T I O N',font=('AvenirNext-DemiBold',26),text_color=ACCENT);self.add_subview(self.titlelabel)
            self.sub=ui.Label(text='Two liquid jets  /  nonlinear bubble field',font=('AvenirNext-Regular',13),text_color=MUTED);self.add_subview(self.sub)
            self.status=ui.Label(font=('Menlo',10),text_color=INK,number_of_lines=3);self.add_subview(self.status)
            self.pad=BubblePad(self);self.add_subview(self.pad)
            self.buttons=[]
            for title,action in [('Hold',self.toggle),('Regimes',self.preset),('Record',self.record),('Fresh',self.fresh),('×',self.exit)]:
                b=ui.Button(title=title,tint_color=ACCENT,background_color=PANEL,corner_radius=8,font=('AvenirNext-Medium',13));b.action=action;self.add_subview(b);self.buttons.append(b)
            self.scroll=ui.ScrollView();self.add_subview(self.scroll);self.selectors=[]
            for i,(title,values) in enumerate([('Water',list(LIQUIDS)),('Water',list(LIQUIDS)),('Hydrophone',['Hydrophone','Surface'])]):
                b=ui.Button(title=title,tint_color=ACCENT,background_color=PANEL,corner_radius=7,font=('AvenirNext-Medium',12));b.action=self.choose(i,values);self.scroll.add_subview(b);self.selectors.append(b)
            specs=[('rate','Pressure cycle · Hz',0.,1000.,True),('depth','Pressure swing · kPa',0.,140.,False),('bias','Mean absolute pressure · kPa',15.,240.,False),
                   ('flow','Opposing jet speed · m/s',0.,20.,False),('radius','Reference bubble radius · mm',1.0,16.,True),('spread','Radius dispersion',0.,1.,False),
                   ('coupling','Acoustic coupling',0.,1.,False),('cavities','Vapor nucleation',0.,1.,False),('turbulence','Flow turbulence',0.,1.,False),
                   ('viscosity','Viscosity multiplier',.25,12.,True),('gas','Gas bubble / cavity radiation balance',0.,1.,False),('mix','Reflected pressure',0.,1.,False),('volume','Listening gain',0.,1.,False)]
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
                val=dialogs.list_dialog(['Liquid A','Liquid B','Listening position'][i],values)
                if val and val!=self.live.config[i]:
                    c=list(self.live.config);c[i]=val;self.live.config=tuple(c);sender.title=val
            return action
        def toggle(self,sender):
            self.hold=not self.hold;self.live.controls['gate']=float(self.hold);sender.title='Release' if self.hold else 'Hold';self.pad.set_needs_display()
        def record(self,sender):self.live.commands.put('finish' if self.live.recording else 'record')
        def fresh(self,sender):self.live.commands.put('fresh')
        def exit(self,sender):self.close()
        def preset(self,sender):
            name=dialogs.list_dialog('Fluid regime',list(PRESETS))
            if name:
                for k,v in PRESETS[name].items():self.set_value(k,v)
                self.pad.set_needs_display()
        def layout(self):
            w,h=self.width,self.height;ph=min(244,max(102,h*.28))
            self.titlelabel.frame=(16,8,w-32,35);self.sub.frame=(17,43,w-34,20);self.status.frame=(16,66,w-32,43);self.pad.frame=(14,113,w-28,ph)
            y=120+ph
            for i,b in enumerate(self.buttons):b.frame=(14+i*(w-24)/5,y,(w-43)/5,36)
            self.scroll.frame=(0,y+43,w,max(40,h-y-43))
            for i,b in enumerate(self.selectors):b.frame=(14+i*(w-24)/3,4,(w-39)/3,35)
            for i,(label,s,_,_,_,_) in enumerate(self.rows.values()):label.frame=(18,48+i*59,w-36,23);s.frame=(18,71+i*59,w-36,28)
            self.scroll.content_size=(w,59+len(self.rows)*59)
        def update(self):
            m=self.live.metrics
            if self.live.status=='Live':
                self.status.text='%d bubbles  |  min %.1f kPa  |  max R %.1f mm\nNuclei %d  /  collapses %d  /  splits %d\n%s'%(m.get('bubbles',0),m.get('pressure',0),m.get('radius',0),m.get('births',0),m.get('collapses',0),m.get('splits',0),('WAV recording' if self.live.recording else ('Saved '+os.path.basename(self.live.last_saved) if self.live.last_saved else 'DSP load %.0f%%'%(100*self.live.load))))
            else:self.status.text=self.live.status
            self.buttons[2].title='Stop rec' if self.live.recording else 'Record'
            self.pad.set_needs_display()
        def will_close(self):self.live.stop_event.set()
    Instrument().present('fullscreen',hide_title_bar=True)


if __name__=='__main__':
    import sys
    if len(sys.argv)>2 and sys.argv[1]=='--demo':demo(sys.argv[2])
    else:main()