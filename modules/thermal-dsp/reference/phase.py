# -*- coding: utf-8 -*-
"""SPECTRAL PHASE TRANSITION / 2050 LIVE — Pythonista 3.
Real-time stereo song effect, native iOS audio, NumPy, no extra installs.
Standalone MP3/WAV player/effect, not an AUv3 or microphone processor.
Desktop: python SPTF_2050_LIVE.py --self-test
"""
import os
import sys
import math
import time
import wave
import ctypes as C
import threading
import tempfile
import shutil
import uuid
import queue
from contextlib import contextmanager
import numpy as np


FFT_SIZE = 2048
HOP = 512
BANDS = 16
STATES = ('Solid','Liquid','Gas','Plasma')
PRESETS = {
    'Solid': dict(temperature=0., pressure=.5, viscosity=.55, crystal=.98, lattice=220., turbulence=.25, ionization=.85, mix=1., trim=-3.),
    'Liquid': dict(temperature=1./3., pressure=.5, viscosity=.72, crystal=.8, lattice=220., turbulence=.8, ionization=.85, mix=1., trim=-3.),
    'Gas': dict(temperature=2./3., pressure=.5, viscosity=.28, crystal=.8, lattice=220., turbulence=.9, ionization=.85, mix=1., trim=-3.),
    'Plasma': dict(temperature=1., pressure=.5, viscosity=.2, crystal=.8, lattice=220., turbulence=.7, ionization=.95, mix=1., trim=-5.),
}
PARAMS = [
    ('temperature','Temperature',0.,1.,'percent'),
    ('pressure','Pressure',0.,1.,'percent'),
    ('viscosity','Viscosity',0.,1.,'percent'),
    ('crystal','Crystallization',0.,1.,'percent'),
    ('lattice','Lattice fundamental',50.,1000.,'log'),
    ('turbulence','Turbulence',0.,1.,'percent'),
    ('ionization','Ionization / cross-mod',0.,1.,'percent'),
    ('mix','Wet mix',0.,1.,'percent'),
    ('trim','Wet trim',-18.,6.,'db'),
]
HELP = ('Temperature continuously changes the processing law: harmonic lattice, coupled '
        'liquid currents, independent gaseous drift, and plasma cross-modulation. Pressure '
        'favors condensation and confines motion. At 50% pressure the four pure states '
        'are evenly spaced. Viscosity slows movement. Crystallization attracts partials '
        'to multiples of the lattice fundamental. Turbulence drives motion. Ionization '
        'generates sum/difference sidebands between low and high audio bands in plasma. '
        'Reset motion clears current and thermal memory. Bypass is latency-aligned. '
        'Extreme settings may sound granular or phasey.')

def clamp(x, lo, hi):
    return max(lo, min(hi, x))


def stamp(seconds):
    seconds = max(0, int(seconds))
    return '%d:%02d' % (seconds // 60, seconds % 60)


def phase_weights(temperature,pressure):
    t = clamp(temperature+.40*(.5-pressure),0.,1.)*3.
    i = min(2,int(t)); u=t-i; u=u*u*(3.-2.*u)
    w=np.zeros(4); w[i],w[i+1]=1.-u,u
    return w


class PhaseCore:
    """Peak-locked WOLA transport with a continuous material-state law.
    Solid attracts partials to a harmonic lattice. Liquid uses driven,
    neighbor-coupled spectral currents. Gas adds independent thermal drift.
    Plasma adds cross-band multiplication. A shared phase integrator survives
    changes of state. This is a musical analogy, not a thermodynamic simulation.
    """
    def __init__(self, fs, channels, params):
        self.fs, self.channels = float(fs), channels
        self.dt = HOP/self.fs
        self.p = dict(params)
        self.history = np.zeros((FFT_SIZE, channels), dtype=np.float32)
        self.ola = np.zeros_like(self.history)
        w = np.sqrt((.5-.5*np.cos(2*np.pi*np.arange(FFT_SIZE)/FFT_SIZE))/2.)
        self.win = w.astype(np.float32)[:,None]
        self.nbins = FFT_SIZE//2+1
        self.bins = np.arange(self.nbins, dtype=np.float64)
        self.idx = self.bins.astype(np.intp)
        self.bin_hz = self.fs/FFT_SIZE
        self.advance = 2*np.pi*HOP/FFT_SIZE
        self.expected = self.advance*self.bins
        self.center_sign = (1.-2.*(self.idx%2))[:,None]
        self.previous = None
        self.previous_mag = np.zeros(self.nbins)
        self.shift = np.zeros(self.nbins)
        self.phase = np.zeros(self.nbins)
        self.onset = 0.
        self.energy_gain = 1.
        lo = min(max(35., self.bin_hz), self.fs*.1)
        hi = self.fs*.5
        self.meter_edges = np.geomspace(lo, hi, BANDS+1)
        self.meter_index = np.clip(np.searchsorted(self.meter_edges, self.bins*self.bin_hz,
                                                   side='right')-1, 0, BANDS-1)
        centers=np.sqrt(self.meter_edges[:-1]*self.meter_edges[1:])
        hz=self.bins*self.bin_hz
        self.coord=np.interp(np.log2(np.maximum(hz,lo)),np.log2(centers),np.arange(BANDS))
        split=min(1000.,self.fs*.035)
        self.lowmask=(1.-np.clip((hz-.75*split)/(.5*split),0.,1.))[:,None]
        self.highmask=((1.-self.lowmask[:,0])*np.clip((.43*self.fs-hz)/(.03*self.fs),0.,1.))[:,None]
        self.rng=np.random.RandomState(2050)
        self.reset_motion()

    def reset_motion(self):
        # Preserve current phase/OLA history for smooth reset during playback.
        self.fluid=np.zeros(BANDS); self.thermal=np.zeros(self.nbins); self.clock=0.
        self.meter=dict(input=(0.,)*BANDS,output=(0.,)*BANDS,
                        weights=tuple(phase_weights(self.p['temperature'],self.p['pressure'])),motion=0.)

    def _smooth(self, target):
        a = -math.expm1(-self.dt/.055)
        for k in self.p:
            old, goal = self.p[k], target[k]
            if abs(old-goal)<1e-7:
                self.p[k]=goal
            elif k=='lattice':
                self.p[k]=old*math.exp(a*math.log(goal/old))
            else:
                self.p[k]=old+a*(goal-old)

    def _peak_owners(self, mag):
        peaks = np.flatnonzero((mag[1:-1]>=mag[:-2]) & (mag[1:-1]>mag[2:]))+1
        # DC and Nyquist are real, stationary anchors, not movable peaks.
        peaks = np.r_[0,peaks,self.nbins-1]
        # Midpoint boundaries make nearby bins move together, preserving
        # lobes. This is approximate peak tracking rather than source separation.
        mid = (peaks[:-1]+peaks[1:])*.5
        owners = peaks[np.searchsorted(mid,self.bins,side='left')]
        return peaks, owners

    def _scatter(self, spec, destination):
        # Center the transform at N/2, so the neighboring complex window
        # coefficients have consistent phases during fractional translation.
        lo = np.floor(destination).astype(np.intp)
        frac = destination-lo
        # Cubic interpolation kernel. Drop any contribution outside the
        # represented band instead of wrapping it to an unrelated frequency.
        x = frac
        weights = (-.5*x+x*x-.5*x*x*x,
                   1.-2.5*x*x+1.5*x*x*x,
                   .5*x+2.*x*x-1.5*x*x*x,
                   -.5*x*x+.5*x*x*x)
        indices = np.concatenate([lo-1,lo,lo+1,lo+2])
        w = np.concatenate(weights)
        mask = (indices>=0)&(indices<self.nbins)
        idx = indices[mask]
        result = np.empty_like(spec)
        for ch in range(self.channels):
            v = (np.tile(spec[:,ch],4)*w)[mask]
            result[:,ch] = (np.bincount(idx,v.real,minlength=self.nbins)+
                            1j*np.bincount(idx,v.imag,minlength=self.nbins))
        return result

    def _currents(self,energy,p):
        bp=np.bincount(self.meter_index,energy,minlength=BANDS)
        density=np.sqrt(bp/max(float(np.max(bp)),1e-9))
        d=np.pad(density,(1,1),mode='edge')
        gradient=.5*(d[:-2]-d[2:])
        self.clock+=self.dt
        wave=np.sin(2.*np.pi*(.42+1.3*(1.-p['viscosity']))*self.clock+.52*np.arange(BANDS))
        force=.62*gradient+.48*wave
        a=-math.expm1(-self.dt/(.085+.8*p['viscosity']))
        n=np.pad(self.fluid,(1,1),mode='edge')
        self.fluid+=a*(force-self.fluid+.42*(n[:-2]+n[2:]-2.*self.fluid))
        return np.interp(self.coord,np.arange(BANDS),self.fluid)

    def _warp(self, spec):
        p = self.p
        energy = np.mean(spec.real**2+spec.imag**2,axis=1)
        mag = np.sqrt(energy)
        peaks, owners = self._peak_owners(mag)
        # Joint phase difference: phase measured from the complex inner
        # product, so a stereo anti-phase component does not cancel itself.
        if self.previous is None:
            freq = self.bins.copy()
        else:
            cross = np.sum(spec*np.conj(self.previous),axis=1)
            delta = (np.angle(cross)-self.expected+np.pi)%(2*np.pi)-np.pi
            freq = self.bins+np.clip(delta/self.advance,-.75,.75)
            valid = (mag>1e-6)&(self.previous_mag>1e-6)&(np.abs(cross)>1e-12)
            freq = np.where(valid,freq,self.bins)
        self.previous = spec.copy()
        self.previous_mag = mag
        weights=phase_weights(p['temperature'],p['pressure'])
        solid,liquid,gas,plasma=weights
        peak_freq=np.maximum(freq[peaks],.25)*self.bin_hz
        lattice=min(p['lattice'],.2*self.fs)
        snapped=np.minimum(np.maximum(1.,np.floor(peak_freq/lattice+.5))*lattice,.46*self.fs)
        lock=p['crystal']*(snapped-peak_freq)/self.bin_hz
        flow=self._currents(energy,p)[peaks]
        # Ornstein-Uhlenbeck thermal forces; history inherited by moving peaks.
        decay=math.exp(-self.dt/(.065+.55*p['viscosity']))
        thermal=np.clip(decay*self.thermal[peaks]+math.sqrt(1.-decay*decay)*self.rng.normal(size=len(peaks)),-2.8,2.8)
        table=np.zeros(self.nbins); table[peaks]=thermal; self.thermal=table[owners]
        confinement=1.35-.7*p['pressure']
        octaves=confinement*p['turbulence']*(liquid*.24*flow+(gas*.16+plasma*.26)*thermal)
        drift=freq[peaks]*np.expm1(math.log(2.)*np.clip(octaves,-.8,.8))
        desired=(solid+.13*liquid)*lock+drift
        desired=np.clip(desired,-np.maximum(0.,freq[peaks]-.7),np.maximum(0.,self.nbins-1.7-freq[peaks]))
        desired[0]=desired[-1]=0.
        old_shift=self.shift[peaks]
        a=-math.expm1(-self.dt/(.018+.32*p['viscosity']**2))
        movement = old_shift+a*(desired-old_shift)
        movement[0]=movement[-1]=0.
        # Trapezoidal integration of frequency displacement in radians.
        phase_peak = (self.phase[peaks]+self.advance*.5*(old_shift+movement)+np.pi)%(2*np.pi)-np.pi
        phase_peak[0]=phase_peak[-1]=0.
        # Use per-bin history inherited from the previously assigned peak,
        # so a peak that drifts one FFT bin retains its prior motion/phase.
        table_shift = np.zeros(self.nbins)
        table_phase = np.zeros(self.nbins)
        table_shift[peaks],table_phase[peaks] = movement,phase_peak
        self.shift = table_shift[owners]
        self.phase = table_phase[owners]
        amount=clamp(max(float(np.max(np.abs(desired))),float(np.max(np.abs(self.shift))))*5.,0.,1.)
        if amount < 1e-5:
            self.phase.fill(0.)
            self.shift.fill(0.)
            self.energy_gain = 1.
            warped = spec.copy()
        else:
            centered = spec*self.center_sign*np.exp(1j*self.phase[:,None])
            warped = self._scatter(centered,self.bins+self.shift)*self.center_sign
            warped[0] = warped[0].real
            warped[-1] = warped[-1].real
            # Limit collision-driven energy increases; modest compensation
            # for cancellation/interpolation loss, bounded to +3 dB.
            e0 = float(np.sum(np.abs(spec)**2))
            e1 = float(np.sum(np.abs(warped)**2))
            goal = clamp(math.sqrt((e0+1e-12)/(e1+1e-12)),.04,1.41)
            a_gain = -math.expm1(-self.dt/(.012 if goal<self.energy_gain else .11))
            self.energy_gain += a_gain*(goal-self.energy_gain)
            warped *= min(self.energy_gain,1.1*goal)
            warped=spec+amount*(warped-spec)
        return warped,weights,energy,mag

    def _plasma(self,warped,wet,amount):
        if amount<1e-7: return wet
        low=np.fft.irfft(warped*self.lowmask,n=FFT_SIZE,axis=0)
        high=np.fft.irfft(warped*self.highmask,n=FFT_SIZE,axis=0)
        drive=np.minimum(9.,1./np.maximum(.10,np.sqrt(np.mean(low*low,axis=0))))
        # Actual multiplication produces sum and difference frequencies.
        return wet*(1.-.18*amount)+low*high*drive[None,:]*(1.25*amount)

    def _meter(self,energy,mag,wet,weights):
        inp=np.bincount(self.meter_index,energy,minlength=BANDS)
        out=np.bincount(self.meter_index,np.mean(np.abs(np.fft.rfft(wet,axis=0))**2,axis=1),minlength=BANDS)
        norm=max(float(np.max(inp)),float(np.max(out)),1e-10)
        def bars(a): return tuple(np.clip((10.*np.log10(np.maximum(a/norm,1e-8))+48.)/48.,0.,1.))
        bend=np.log2(np.maximum(self.bins+self.shift,.5)/np.maximum(self.bins,.5))
        self.meter=dict(input=bars(inp),output=bars(out),weights=tuple(weights),
                        motion=float(12.*np.sum(mag*np.abs(bend))/(float(np.sum(mag))+1e-12)))

    def process(self, samples, target):
        samples = np.asarray(samples,dtype=np.float32)
        if samples.ndim!=2 or samples.shape[1]!=self.channels or len(samples)%HOP:
            raise ValueError('PhaseCore requires whole analysis hops.')
        result = np.empty_like(samples)
        for i in range(0,len(samples),HOP):
            self._smooth(target)
            self.history[:-HOP] = self.history[HOP:]
            self.history[-HOP:] = samples[i:i+HOP]
            spec = np.fft.rfft(self.history*self.win,axis=0)
            warped,weights,energy,mag = self._warp(spec)
            wet = np.fft.irfft(warped,n=FFT_SIZE,axis=0)
            wet=self._plasma(warped,wet,weights[3]*self.p['ionization'])
            self._meter(energy,mag,wet,weights)
            self.ola += (wet*self.win*10.**(self.p['trim']/20.)).astype(np.float32)
            w = self.ola[:HOP]
            mag = np.abs(w)
            over = np.maximum(mag-.88,0.)
            limited = np.where(mag>.88,np.sign(w)*(.88+.119*over/(.119+over)),w)
            mix = self.p['mix']
            result[i:i+HOP] = (1.-mix)*self.history[:HOP]+mix*limited
            self.ola[:-HOP] = self.ola[HOP:]
            self.ola[-HOP:] = 0.
        if not np.isfinite(result).all():
            raise FloatingPointError('Non-finite audio output.')
        return np.clip(result,-1.,1.,out=result)


class PhaseStream:
    """Align the WOLA output with the source, including the final partial hop.

    At start/seek read only N-H frames ahead, discard the initial delayed
    samples, and then feed each requested hop. At EOF feed zeros until every
    real input sample has emerged. Never render ahead by more than N-H plus
    the native playback queue. Reset/seek discards the previous field_state.
    """
    def __init__(self, reader, params):
        self.reader = reader
        self.core = PhaseCore(reader.fs,reader.channels,params)
        self.pending = 0
        self.eof = False
        n = FFT_SIZE-HOP
        raw = self._read(n)
        self.pending = len(raw)
        self.core.process(self._pad(raw,n),params)

    def _read(self,count):
        if self.eof:
            return np.empty((0,self.reader.channels),np.float32)
        raw = self.reader.read(count)
        if len(raw)<count:
            self.eof = True
        return np.clip(np.nan_to_num(raw),-4.,4.)

    def _pad(self,raw,count):
        if len(raw)==count:
            return raw
        out = np.zeros((count,self.reader.channels),np.float32)
        out[:len(raw)] = raw
        return out

    def read(self,count,params):
        # Transport uses whole hops, including the final request.
        if count%HOP:
            raise ValueError('Streaming requests must be hop aligned.')
        raw = self._read(count)
        self.pending += len(raw)
        n = min(count,self.pending)
        if not n:
            return np.empty((0,self.reader.channels),np.float32)
        result = self.core.process(self._pad(raw,count),params)[:n]
        self.pending -= n
        return result


# ---------- Audio reading: native iOS decoder, portable WAV fallback ----------
U32 = C.c_uint32
I32 = C.c_int32
I64 = C.c_int64
PTR = C.c_void_p


def fourcc(code):
    return int.from_bytes(code.encode('ascii'), 'big')


class ASBD(C.Structure):
    _fields_ = [('mSampleRate', C.c_double), ('mFormatID', U32),
                ('mFormatFlags', U32), ('mBytesPerPacket', U32),
                ('mFramesPerPacket', U32), ('mBytesPerFrame', U32),
                ('mChannelsPerFrame', U32), ('mBitsPerChannel', U32),
                ('mReserved', U32)]


class AudioBuffer(C.Structure):
    _fields_ = [('mNumberChannels', U32), ('mDataByteSize', U32), ('mData', PTR)]


class AudioBufferList(C.Structure):
    _fields_ = [('mNumberBuffers', U32), ('mBuffers', AudioBuffer * 1)]


def signature(lib, name, args, result):
    fn = getattr(lib, name)
    fn.argtypes, fn.restype = args, result
    return fn


def oscheck(status, operation):
    if status:
        raw = (int(status) & 0xffffffff).to_bytes(4, 'big')
        readable = raw.decode('ascii', 'replace') if all(32 <= c < 127 for c in raw) else str(status)
        raise IOError('%s failed (AudioToolbox %s).' % (operation, readable))


class IOSAudioReader:
    """Native ExtAudioFile -> interleaved float32, in small blocks."""
    def __init__(self, path):
        at = C.CDLL('/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox')
        cf = C.CDLL('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation')
        url_create = signature(cf, 'CFURLCreateFromFileSystemRepresentation',
                               [PTR, C.POINTER(C.c_ubyte), C.c_long, C.c_bool], PTR)
        release = signature(cf, 'CFRelease', [PTR], None)
        open_file = signature(at, 'ExtAudioFileOpenURL', [PTR, C.POINTER(PTR)], I32)
        get = signature(at, 'ExtAudioFileGetProperty',
                        [PTR, U32, C.POINTER(U32), PTR], I32)
        setprop = signature(at, 'ExtAudioFileSetProperty', [PTR, U32, U32, PTR], I32)
        self._read = signature(at, 'ExtAudioFileRead',
                               [PTR, C.POINTER(U32), C.POINTER(AudioBufferList)], I32)
        self._seek = signature(at, 'ExtAudioFileSeek', [PTR, I64], I32)
        self._dispose = signature(at, 'ExtAudioFileDispose', [PTR], I32)
        self.handle = PTR()
        data = os.fsencode(os.path.abspath(path))
        data_ptr = (C.c_ubyte * len(data)).from_buffer_copy(data)
        url = url_create(None, data_ptr, len(data), False)
        if not url:
            raise IOError('Could not make a file URL.')
        try:
            oscheck(open_file(url, C.byref(self.handle)), 'Open audio file')
        finally:
            release(url)
        try:
            source = ASBD()
            size = U32(C.sizeof(source))
            oscheck(get(self.handle, fourcc('ffmt'), C.byref(size), C.byref(source)), 'Read audio format')
            self.fs = int(round(source.mSampleRate))
            self.channels = int(source.mChannelsPerFrame)
            if self.fs <= 0 or self.channels not in (1, 2):
                raise ValueError('Choose a mono or stereo audio file with a valid sample rate.')
            frames = I64()
            size = U32(C.sizeof(frames))
            oscheck(get(self.handle, fourcc('#frm'), C.byref(size), C.byref(frames)), 'Read audio duration')
            self.frames = max(0, frames.value)
            # Linear PCM, IEEE float + packed, native little endian, interleaved.
            stride = 4*self.channels
            fmt = ASBD(float(self.fs), fourcc('lpcm'), 1 | 8,
                       stride, 1, stride, self.channels, 32, 0)
            oscheck(setprop(self.handle, fourcc('cfmt'), C.sizeof(fmt), C.byref(fmt)), 'Set PCM decoder format')
        except Exception:
            self.close()
            raise

    def seek(self, frame):
        oscheck(self._seek(self.handle, int(frame)), 'Seek audio file')

    def read(self, frames):
        arr = np.empty((frames, self.channels), dtype=np.float32)
        count = U32(frames)
        abl = AudioBufferList()
        abl.mNumberBuffers = 1
        abl.mBuffers[0].mNumberChannels = self.channels
        abl.mBuffers[0].mDataByteSize = arr.nbytes
        abl.mBuffers[0].mData = arr.ctypes.data
        oscheck(self._read(self.handle, C.byref(count), C.byref(abl)), 'Decode audio')
        if count.value > frames:
            raise IOError('Audio decoder returned an invalid frame count.')
        return arr[:count.value]

    def close(self):
        if self.handle:
            self._dispose(self.handle)
            self.handle = PTR()


class WaveReader:
    """Desktop fallback and fallback for ordinary PCM WAV on iOS."""
    def __init__(self, path):
        self.w = wave.open(path, 'rb')
        self.fs, self.channels = self.w.getframerate(), self.w.getnchannels()
        self.frames, self.width = self.w.getnframes(), self.w.getsampwidth()
        if self.channels not in (1, 2) or self.width not in (1, 2, 3, 4):
            self.close()
            raise ValueError('Choose a mono or stereo integer PCM WAV.')

    def seek(self, frame):
        self.w.setpos(int(frame))

    def read(self, frames):
        raw = self.w.readframes(frames)
        if self.width == 1:
            arr = (np.frombuffer(raw, dtype=np.uint8).astype(np.float32)-128.)/128.
        elif self.width == 2:
            arr = np.frombuffer(raw, dtype='<i2').astype(np.float32)/32768.
        elif self.width == 3:
            a = np.frombuffer(raw, dtype=np.uint8).reshape(-1, 3).astype(np.int32)
            v = a[:, 0] | (a[:, 1] << 8) | (a[:, 2] << 16)
            arr = ((v ^ 0x800000)-0x800000).astype(np.float32)/8388608.
        else:
            arr = np.frombuffer(raw, dtype='<i4').astype(np.float32)/2147483648.
        return arr.reshape(-1, self.channels)

    def close(self):
        self.w.close()


IS_IOS = sys.platform == 'ios' or 'Pythonista' in (sys.executable or '')
try:
    import ui
    import dialogs
    import console
    IS_IOS = True
except ImportError:
    ui = None


def open_audio(path):
    if IS_IOS:
        try:
            return IOSAudioReader(path)
        except Exception as native_error:
            if os.path.splitext(path)[1].lower() in ('.wav', '.wave'):
                try:
                    return WaveReader(path)
                except Exception:
                    pass
            raise IOError('Could not decode audio: %s' % native_error)
    return WaveReader(path)


def audio_info(path):
    r = open_audio(path)
    try:
        return r.fs, r.channels, r.frames
    finally:
        r.close()


# ---------- Native output: AVAudioEngine / AVAudioPlayerNode ----------
# No Python callback runs on the hardware's audio thread. A producer fills
# a fixed pool of native PCM buffers, and the player consumes them natively.
@contextmanager
def pool():
    if not IS_IOS:
        yield
        return
    try:
        from objc_util import autoreleasepool
    except ImportError:
        # Older objc_util builds: use the Objective-C runtime pool directly.
        lib = C.CDLL(None)
        push = signature(lib, 'objc_autoreleasePoolPush', [], PTR)
        pop = signature(lib, 'objc_autoreleasePoolPop', [PTR], None)
        token = push()
        try:
            yield
        finally:
            pop(token)
    else:
        with autoreleasepool():
            yield


class NativeOutput:
    def __init__(self, fs, channels, block_frames, slots):
        from objc_util import ObjCClass, load_framework, sel, c
        load_framework('AVFoundation')
        self.engine = self.node = self.session = None
        self.buffers = []
        self.end = []
        self.channels = channels
        self.fs = fs
        self.block_frames = block_frames
        try:
            self.session = ObjCClass('AVAudioSession').sharedInstance()
            if not self.session.setCategory_error_('AVAudioSessionCategoryPlayback', None):
                raise RuntimeError('Could not configure the iOS playback session.')
            # Hardware may choose a different I/O duration; not required.
            try:
                self.session.setPreferredIOBufferDuration_error_(0.012, None)
            except Exception:
                pass
            if not self.session.setActive_error_(True, None):
                raise RuntimeError('Could not activate the iOS audio session.')
            self.engine = ObjCClass('AVAudioEngine').alloc().init()
            self.node = ObjCClass('AVAudioPlayerNode').alloc().init()
            self.format = ObjCClass('AVAudioFormat').alloc().initStandardFormatWithSampleRate_channels_(float(fs), channels)
            if not self.format:
                raise RuntimeError('Could not create the native PCM format.')
            self.engine.attachNode_(self.node)
            self.engine.connect_to_format_(self.node, self.engine.mainMixerNode(), self.format)
            # Fixed allocations; use standard non-interleaved float32 PCM.
            PCM = ObjCClass('AVAudioPCMBuffer')
            # Explicit pointer signature for floatChannelData (float **).
            # A fixed C function pointer avoids changing objc_msgSend's
            # global ctypes signature or installing a Python audio callback.
            data_type = C.POINTER(C.POINTER(C.c_float))
            address = C.cast(c.objc_msgSend, PTR).value
            self.get_data = C.CFUNCTYPE(data_type, PTR, PTR)(address)
            self.data_sel = sel('floatChannelData')
            for _ in range(slots):
                b = PCM.alloc().initWithPCMFormat_frameCapacity_(self.format, block_frames)
                if not b:
                    raise RuntimeError('Could not allocate a playback buffer.')
                self.buffers.append(b)
                self.end.append(None)
            self.engine.prepare()
            if not self.engine.startAndReturnError_(None):
                raise RuntimeError('AVAudioEngine could not start. Check the audio route.')
        except Exception:
            self.close()
            raise

    def played(self):
        t = self.node.lastRenderTime()
        if t:
            p = self.node.playerTimeForNodeTime_(t)
            if p and p.isSampleTimeValid():
                return max(0, int(p.sampleTime()))
        return None

    def free_count(self, played):
        return sum(v is None or v <= played for v in self.end)

    def schedule(self, samples, end_frame, played):
        # Buffers are only reused after the player's render clock has passed
        # their end. Retain all the native buffer objects until stop/close.
        slot = next((i for i, e in enumerate(self.end)
                     if e is None or e <= played), None)
        if slot is None:
            raise RuntimeError('No free native playback buffer.')
        n = len(samples)
        if not 0 < n <= self.block_frames:
            raise ValueError('Invalid playback buffer length.')
        b = self.buffers[slot]
        b.setFrameLength_(n)
        dest = self.get_data(b.ptr, self.data_sel)
        if not dest:
            raise RuntimeError('Native PCM buffer has no writable channels.')
        planar = np.ascontiguousarray(samples.T, dtype=np.float32)
        for ch in range(self.channels):
            C.memmove(dest[ch], planar[ch].ctypes.data, n*4)
        # nil completion handler: no objc/ctypes Python callback in audio RT.
        self.node.scheduleBuffer_completionHandler_(b, None)
        self.end[slot] = end_frame

    def play(self):
        self.node.play()

    def pause(self):
        self.node.pause()

    def reset(self):
        self.node.stop()
        self.end[:] = [None]*len(self.end)

    def close(self):
        if self.node is not None:
            try:
                self.node.stop()
            except Exception:
                pass
        if self.engine is not None:
            try:
                self.engine.stop()
                if self.node is not None:
                    self.engine.detachNode_(self.node)
            except Exception:
                pass
        # Engine stopped before dropping the buffers it might be reading.
        self.buffers[:] = []
        self.node = self.engine = None
        if self.session is not None:
            try:
                self.session.setActive_error_(False, None)
            except Exception:
                pass
            self.session = None


# ---------- Streaming producer / transport ----------
class LiveTransport:
    """One worker owns the decoder, native engine and persistent DSP.

    The UI only sends commands and replaces immutable target dictionaries.
    All audio buffers are short; playback starts after a few blocks, never
    after the entire song. Queue lead is bounded and measured in frames.
    """
    def __init__(self, path, fs, frames, params, start=0., bypass=False,
                 safe=False, reader_factory=open_audio, output_factory=NativeOutput):
        self.path = path
        self.fs, self.frames = fs, frames
        self.target = (dict(params), bool(bypass))
        self.safe = bool(safe)
        self.commands = queue.Queue()
        self.field_state = None
        self.stop_event = threading.Event()
        self.reader_factory, self.output_factory = reader_factory, output_factory
        self.initial_frame = int(clamp(start*fs, 0, max(0,frames-1)))
        self.report = dict(state='starting', pos=self.initial_frame/fs,
                           load=0., lead=0., peak=0., underruns=0, error='')
        self.thread = threading.Thread(target=self.run, daemon=True)

    def start(self):
        self.thread.start()

    def stop(self):
        self.stop_event.set()

    def seek(self, seconds):
        self.commands.put(('seek', float(seconds)))

    def reset_field(self):
        self.commands.put(('reset_field', None))

    def pause(self):
        self.commands.put(('pause', None))

    def resume(self):
        self.commands.put(('resume', None))

    def params(self, values, bypass):
        self.target = (dict(values), bool(bypass))

    def effective(self):
        values, bypass = self.target
        p = dict(values)
        if bypass:
            p['mix'] = 0.
        return p

    def run(self):
        reader = sink = None
        state = 'starting'
        pos = self.initial_frame/self.fs
        load = lead = peak = 0.
        underruns = 0
        error = ''
        try:
            with pool():
                reader = self.reader_factory(self.path)
                fs, channels = reader.fs, reader.channels
                if fs != self.fs:
                    raise RuntimeError('Audio sample rate changed after loading.')
                block_frames = max(HOP, int(round(fs*.022/HOP))*HOP)
                # Low: ~66 ms max queued audio. Safe: ~132 ms.
                target_blocks = 6 if self.safe else 3
                max_blocks = 8
                sink = self.output_factory(fs, channels, block_frames, max_blocks+2)
                reader.seek(self.initial_frame)
                field = PhaseStream(reader, self.effective())
                self.field_state = field.core.meter
            origin = self.initial_frame
            submitted = played = 0
            started = paused = eof = False
            drain_time = None
            last_clock_at = time.monotonic()
            last_report = 0.
            while not self.stop_event.is_set():
                with pool():
                    # Coalesce rapid seeks (sliding the playhead).
                    seek_to = None
                    while True:
                        try:
                            command, value = self.commands.get_nowait()
                        except queue.Empty:
                            break
                        if command == 'seek':
                            seek_to = int(clamp(value*fs, 0, max(0,self.frames-1)))
                        elif command == 'reset_field':
                            field.core.reset_motion()
                            self.field_state = field.core.meter
                        elif command == 'pause':
                            paused = True
                            if started:
                                sink.pause()
                        elif command == 'resume':
                            if paused and started:
                                sink.play()
                                last_clock_at = time.monotonic()
                            paused = False
                    if seek_to is not None:
                        sink.reset()
                        reader.seek(seek_to)
                        origin = seek_to
                        submitted = played = 0
                        started = eof = False
                        drain_time = None
                        field = PhaseStream(reader, self.effective())
                        self.field_state = field.core.meter
                        last_clock_at = time.monotonic()
                    if started and not paused:
                        raw = sink.played()
                        if raw is not None:
                            new_played = max(played, min(raw, submitted))
                            if new_played > played:
                                last_clock_at = time.monotonic()
                            played = new_played
                        if time.monotonic()-last_clock_at > 4.0:
                            raise RuntimeError('Playback clock stopped. Press Play to retry or reconnect your audio route.')
                        # A drained non-final queue means the producer missed
                        # its deadline. Restart the node timeline and increase
                        # lead rather than letting stale timestamps accumulate.
                        if submitted and played >= submitted and not eof:
                            underruns += 1
                            sink.reset()
                            origin += submitted
                            submitted = played = 0
                            started = False
                            target_blocks = min(max_blocks, target_blocks+1)
                    if not paused:
                        # Fill only to the configured short lead. Control
                        # snapshots are read for *each* newly produced block.
                        while (not eof and not self.stop_event.is_set() and
                               submitted-played < target_blocks*block_frames and
                               sink.free_count(played) > 0):
                            t0 = time.monotonic()
                            remaining = target_blocks*block_frames-(submitted-played)
                            count = min(block_frames, max(1, remaining))
                            # Avoid tiny fragmented buffers when the audio
                            # clock advances by less than one producer block.
                            if started and count < block_frames:
                                break
                            wet = field.read(count, self.effective())
                            n = len(wet)
                            if not n:
                                eof = True
                                break
                            self.field_state = field.core.meter
                            peak = float(np.max(np.abs(wet)))
                            sink.schedule(wet, submitted+n, played)
                            submitted += n
                            elapsed = time.monotonic()-t0
                            ratio = elapsed/(n/fs)
                            load = ratio if load == 0. else .92*load+.08*ratio
                            if n < count:
                                eof = True
                            # Do not let controls/stop starve while priming.
                            if not self.commands.empty():
                                break
                        if not started and submitted > 0:
                            sink.play()
                            started = True
                            last_clock_at = time.monotonic()
                    now = time.monotonic()
                    pos = (origin+played)/fs
                    lead = (submitted-played)/fs
                    state = 'paused' if paused else ('playing' if started else 'starting')
                    if not paused and eof and (not started or played >= submitted):
                        if drain_time is None:
                            drain_time = now
                        # Allow the native mixer / hardware a short drain.
                        if now-drain_time >= .12:
                            state = 'ended'
                            pos = (origin+submitted)/fs
                            break
                    else:
                        drain_time = None
                    if now-last_report >= .04:
                        self.report = dict(state=state, pos=pos, load=load,
                                           lead=lead, peak=peak, underruns=underruns, error='')
                        last_report = now
                # Playback is native and continues while the producer sleeps.
                self.stop_event.wait(.012 if paused else .003)
            if self.stop_event.is_set():
                state = 'stopped'
        except Exception as exc:
            state, error = 'error', str(exc)
            import traceback
            traceback.print_exc()
        finally:
            try:
                if sink is not None or reader is not None:
                    with pool():
                        if sink is not None:
                            try:
                                sink.close()
                            except Exception:
                                pass
                        if reader is not None:
                            try:
                                reader.close()
                            except Exception:
                                pass
            finally:
                self.report = dict(state=state, pos=pos, load=load, lead=0.,
                                   peak=0., underruns=underruns, error=error)

# ---------- Pythonista UI ----------
if ui is not None:
    BG, PANEL, FG, SUB, ACCENT = '#11151d', '#202936', '#f2f4f8', '#aab7cb', '#9ac5ff'

    class FilterApp(ui.View):
        def __init__(self):
            super().__init__()
            self.name = 'Spectral Phase / LIVE'
            self.background_color = BG
            self.params = dict(PRESETS['Liquid'])
            self.path = None
            self.fs = self.channels = self.frames = 0
            self.transport = None
            self.cursor = 0.
            self.bypass = False
            self.closed = self.loading = False
            self.seek_until = 0.
            self.workdir = tempfile.mkdtemp(prefix='sptf-live-')
            self.scroll = ui.ScrollView(background_color=BG)
            self.add_subview(self.scroll)
            self.footer = ui.View(background_color=PANEL)
            self.add_subview(self.footer)
            self.heading = self.label('PHASE / 2050 LIVE', 24, FG, bold=True)
            self.subtitle = self.label('THERMAL SPECTRAL MATERIAL', 10, ACCENT, bold=True)
            self.load = self.button('Load MP3 / WAV from Files', self.pick, primary=True)
            self.fileinfo = self.label('No song loaded', 13, SUB, lines=2)
            self.mode_label = self.label('Preset', 12, SUB, bold=True)
            self.preset = ui.SegmentedControl()
            self.preset.segments = list(PRESETS)
            self.preset.selected_index = 1
            self.preset.tint_color = ACCENT
            self.preset.action = self.choose_preset
            self.scroll.add_subview(self.preset)
            self.field_state_label = self.label('SPECTRAL FIELD  |  LOW → HIGH', 12, ACCENT, bold=True)
            self.field_state_graph = ui.View(background_color=PANEL)
            self.field_state_graph.corner_radius = 7
            self.scroll.add_subview(self.field_state_graph)
            self.field_state_bars = []
            for j in range(BANDS):
                track = ui.View(background_color='#354151')
                strain = ui.View(background_color=ACCENT)
                fatigue = ui.View(background_color='#ef9ed8')
                track.add_subview(strain)
                track.add_subview(fatigue)
                self.field_state_graph.add_subview(track)
                self.field_state_bars.append((track,strain,fatigue))
            self.field_state_readout = self.label('Blue: input | Pink: output', 11, SUB, lines=2)
            self.reset_field = self.button('Reset motion / clear thermal history', self.clear_field_state)
            self.controls = {}
            for key, name, lo, hi, scale in PARAMS:
                lab = self.label(name, 14, FG)
                val = self.label('', 13, ACCENT)
                val.alignment = ui.ALIGN_RIGHT
                sl = ui.Slider()
                sl.name = key
                sl.tint_color = ACCENT
                sl.action = self.change_parameter
                try:
                    sl.continuous = True
                except AttributeError:
                    pass
                self.scroll.add_subview(sl)
                self.controls[key] = lab, val, sl, lo, hi, scale
            self.latency_label = self.label('Playback buffering (change before Play)', 12, SUB)
            self.latency = ui.SegmentedControl()
            self.latency.segments = ['Low latency', 'Safe buffer']
            self.latency.selected_index = 0
            self.latency.tint_color = ACCENT
            self.scroll.add_subview(self.latency)
            self.note = self.label(HELP+' Safe buffer helps if playback stutters. Start with low speaker volume.', 12, SUB, lines=0)
            self.position_label = self.label('0:00 / 0:00', 13, FG, parent=self.footer)
            self.position = ui.Slider()
            self.position.tint_color = ACCENT
            self.position.action = self.seek
            try:
                self.position.continuous = False
            except AttributeError:
                pass
            self.footer.add_subview(self.position)
            self.play = self.button('Play', self.toggle_play, primary=True, parent=self.footer)
            self.stop = self.button('Stop', self.stop_play, parent=self.footer)
            self.ab = self.button('FX ON', self.toggle_bypass, parent=self.footer)
            self.status = self.label('Load a song to begin.', 12, SUB, lines=2, parent=self.footer)
            self.meter_bg = ui.View(background_color='#354151')
            self.meter_fill = ui.View(background_color=ACCENT)
            self.meter_bg.add_subview(self.meter_fill)
            self.footer.add_subview(self.meter_bg)
            self.refresh_controls()
            self.draw_field_state(None)
            self.refresh_buttons()
            self.update_interval = .12

        def label(self, text, size, color, bold=False, lines=1, parent=None):
            label = ui.Label(text=text, text_color=color, number_of_lines=lines)
            label.font = ('<system-bold>' if bold else '<system>', size)
            (self.scroll if parent is None else parent).add_subview(label)
            return label

        def button(self, title, action, primary=False, parent=None):
            button = ui.Button(title=title)
            button.font = ('<system-bold>', 14)
            button.background_color = ACCENT if primary else '#354151'
            button.tint_color = BG if primary else FG
            button.corner_radius = 8
            button.action = action
            (self.scroll if parent is None else parent).add_subview(button)
            return button

        def layout(self):
            if not hasattr(self, 'meter_bg'):
                return
            fh = 145
            self.scroll.frame = (0, 0, self.width, max(0, self.height-fh))
            self.footer.frame = (0, max(0, self.height-fh), self.width, fh)
            x, w, y = 16, max(40, self.width-32), 12
            def place(view, height, gap=7):
                nonlocal y
                view.frame = (x, y, w, height)
                y += height+gap
            place(self.heading, 31, 0)
            place(self.subtitle, 18, 9)
            place(self.load, 42)
            place(self.fileinfo, 38, 6)
            place(self.mode_label, 18, 3)
            place(self.preset, 34, 10)
            place(self.field_state_label, 17, 3)
            place(self.field_state_graph, 72, 3)
            bw = max(1.,(w-14.)/BANDS-3.)
            for i,(track,strain,fatigue) in enumerate(self.field_state_bars):
                track.frame = (7+i*(w-14.)/BANDS,6,bw,60)
                strain.frame = fatigue.frame = (0,60,bw,0)
            place(self.field_state_readout, 32, 5)
            place(self.reset_field, 33, 12)
            for key, _, _, _, _ in PARAMS:
                lab, val, slider, _, _, _ = self.controls[key]
                lab.frame = (x, y, w*.59, 19)
                val.frame = (x+w*.59, y, w*.41, 19)
                slider.frame = (x, y+19, w, 29)
                y += 51
            place(self.latency_label, 20, 3)
            place(self.latency, 34, 9)
            place(self.note, 220 if w < 400 else 155, 12)
            self.scroll.content_size = (self.width, y)
            self.position_label.frame = (x, 3, w, 17)
            self.position.frame = (x, 18, w, 27)
            bw = (w-12)/3.
            for i, b in enumerate((self.play, self.stop, self.ab)):
                b.frame = (x+i*(bw+6), 48, bw, 35)
            self.status.frame = (x, 87, w, 36)
            self.meter_bg.frame = (x, 127, w, 5)
            self.meter_fill.frame = (0, 0, 0, 5)

        def parameter_label(self, key):
            _, lab, _, _, _, scale = self.controls[key]
            v = self.params[key]
            lab.text = ('%d Hz' % round(v) if scale == 'log' else
                        '%.2g s' % v if scale == 'time' else
                        '%+.1f dB' % v if scale == 'db' else
                        '%.1f agents' % v if scale == 'count' else '%+.1f st' % v if scale == 'semitone' else '%d%%' % round(100*v))

        def refresh_controls(self):
            for key, (_, _, sl, lo, hi, scale) in self.controls.items():
                v = self.params[key]
                sl.value = math.log(v/lo)/math.log(hi/lo) if scale in ('log','time') else (v-lo)/(hi-lo)
                self.parameter_label(key)

        def send_parameters(self):
            if self.transport:
                self.transport.params(self.params, self.bypass)

        def change_parameter(self, sender):
            key = sender.name
            _, _, _, lo, hi, scale = self.controls[key]
            self.params[key] = lo*(hi/lo)**sender.value if scale in ('log','time') else lo+(hi-lo)*sender.value
            self.parameter_label(key)
            self.send_parameters()
            if not self.transport: self.draw_field_state(None)

        def choose_preset(self, sender):
            if 0 <= sender.selected_index < len(PRESETS):
                self.params = dict(PRESETS[list(PRESETS)[sender.selected_index]])
                self.refresh_controls()
                self.send_parameters()
                if not self.transport: self.draw_field_state(None)

        def clear_field_state(self, sender):
            if self.transport:
                self.transport.reset_field()
            else:
                self.draw_field_state(None)

        def draw_field_state(self,state):
            for i,(track,inp,out) in enumerate(self.field_state_bars):
                d=clamp(float(state['input'][i]),0.,1.) if state else 0.
                f=clamp(float(state['output'][i]),0.,1.) if state else 0.
                w,h=track.width,track.height
                inp.frame=(0,h*(1.-d),w*.55,h*d)
                out.frame=(w*.58,h*(1.-f),w*.42,h*f)
            weights=state['weights'] if state else phase_weights(self.params['temperature'],self.params['pressure'])
            parts=['%s %.0f%%'%(s,100*w) for s,w in zip(STATES,weights) if w>.005]
            self.field_state_readout.text=' / '.join(parts)+('\nMean motion: %.2f st | Blue in / Pink out'%state['motion'] if state else '\nBlue in / Pink out')

        def toggle_bypass(self, sender):
            self.bypass = not self.bypass
            self.ab.title = 'DRY / FX OFF' if self.bypass else 'FX ON'
            self.ab.tint_color = SUB if self.bypass else ACCENT
            self.send_parameters()

        def refresh_buttons(self):
            active = self.transport is not None
            state = self.transport.report['state'] if active else 'idle'
            stopping = active and self.transport.stop_event.is_set()
            self.load.enabled = not active and not self.loading
            self.latency.enabled = not active
            self.play.enabled = bool(self.path) and not self.loading and not stopping and state != 'starting'
            self.stop.enabled = active and not stopping
            self.position.enabled = bool(self.path) and not self.loading and not stopping
            self.play.title = 'Pause' if state == 'playing' else 'Resume' if state == 'paused' else 'Play'

        @ui.in_background
        def pick(self, sender):
            if self.transport or self.loading or self.closed:
                return
            self.loading = True
            ui.delay(self.refresh_buttons, 0.)
            local = None
            try:
                if hasattr(dialogs, 'pick_document'):
                    path = dialogs.pick_document(types=['public.audio'])
                else:
                    path = console.input_alert('Audio file', 'Enter a local MP3/WAV path', '', 'Load')
                if not path:
                    return
                path = os.path.abspath(os.path.expanduser(path))
                # Copy the imported original (not a processed audio file).
                local = os.path.join(self.workdir, uuid.uuid4().hex[:8]+'-'+os.path.basename(path))
                shutil.copyfile(path, local)
                fs, channels, frames = audio_info(local)
                if frames <= 0:
                    raise ValueError('Audio file contains no frames.')
                ui.delay(lambda p=local, n=os.path.basename(path), f=fs, c=channels, t=frames: self.loaded(p,n,f,c,t), 0.)
                local = None
            except KeyboardInterrupt:
                pass
            except Exception as exc:
                message = 'Load failed: '+str(exc)
                ui.delay(lambda m=message: self.show_error(m), 0.)
            finally:
                if local:
                    try:
                        os.remove(local)
                    except OSError:
                        pass
                self.loading = False
                ui.delay(self.refresh_buttons, 0.)
                if self.closed:
                    shutil.rmtree(self.workdir, ignore_errors=True)

        def loaded(self, path, name, fs, channels, frames):
            if self.closed:
                return
            old = self.path
            self.path, self.fs, self.channels, self.frames = path, fs, channels, frames
            if old and old != path:
                try:
                    os.remove(old)
                except OSError:
                    pass
            self.cursor = 0.
            self.position.value = 0.
            self.fileinfo.text = '%s\n%s | %d Hz | %s' % (name, stamp(frames/fs), fs, 'Stereo' if channels == 2 else 'Mono')
            self.status.text = 'Ready. Press Play to heat the spectral medium.'
            self.position_label.text = '0:00 / '+stamp(frames/fs)
            self.refresh_buttons()

        def toggle_play(self, sender):
            if not self.path or self.loading:
                return
            if self.transport:
                state = self.transport.report['state']
                if state == 'playing':
                    self.transport.pause()
                elif state == 'paused':
                    self.transport.resume()
                return
            if self.cursor >= self.frames/self.fs-.03:
                self.cursor = 0.
            self.transport = LiveTransport(self.path, self.fs, self.frames,
                                           self.params, start=self.cursor,
                                           bypass=self.bypass, safe=self.latency.selected_index==1)
            self.transport.start()
            self.status.text = 'Starting live audio…'
            self.refresh_buttons()

        def stop_play(self, sender):
            if self.transport:
                self.transport.stop()
                self.status.text = 'Stopping…'
                self.refresh_buttons()

        def seek(self, sender):
            if not self.fs:
                return
            self.cursor = self.position.value*self.frames/self.fs
            self.position_label.text = stamp(self.cursor)+' / '+stamp(self.frames/self.fs)
            self.seek_until = time.monotonic()+.5
            if self.transport and not self.transport.stop_event.is_set():
                self.transport.seek(self.cursor)

        def show_error(self, message):
            if not self.closed:
                self.status.text = message
                print(message)

        def update(self):
            t = self.transport
            if t:
                r = t.report
                state = r['state']
                if not t.thread.is_alive():
                    self.transport = None
                    self.cursor = 0. if state in ('stopped', 'ended') else r['pos']
                    self.meter_fill.frame = (0,0,0,5)
                    self.draw_field_state(None)
                    if state == 'error':
                        self.show_error('Playback failed: '+r['error'])
                    else:
                        self.status.text = 'Song ended.' if state=='ended' else 'Stopped.'
                    self.refresh_buttons()
                else:
                    self.draw_field_state(t.field_state)
                    if state in ('playing', 'paused'):
                        self.status.text = '%s | DSP %.0f%% | Queue %.0f ms | Gaps %d' % (
                            'PAUSED' if state=='paused' else ('DRY' if self.bypass else 'LIVE FX'),
                            100*r['load'], 1000*r['lead'], r['underruns'])
                        self.meter_fill.frame = (0,0,self.meter_bg.width*clamp(r['peak'],0.,1.),5)
                    if time.monotonic() >= self.seek_until:
                        self.cursor = r['pos']
                    self.refresh_buttons()
            if self.fs and time.monotonic() >= self.seek_until:
                total = self.frames/self.fs
                self.position.value = clamp(self.cursor/total, 0., 1.)
                self.position_label.text = stamp(self.cursor)+' / '+stamp(total)

        def will_close(self):
            self.closed = True
            t = self.transport
            if t:
                t.stop()
            folder = self.workdir
            if not self.loading:
                def cleanup():
                    if t:
                        t.thread.join()
                    shutil.rmtree(folder, ignore_errors=True)
                threading.Thread(target=cleanup, daemon=True).start()


# ---------- Desktop self-test ----------
def self_test():
    fs=48000
    rng=np.random.RandomState(2050)
    p=dict(PRESETS['Liquid'])
    x=rng.uniform(-.4,.4,(HOP*20,2)).astype(np.float32)
    class ArrayReader:
        def __init__(self,a):
            self.a=a;self.fs=fs;self.channels=a.shape[1];self.frames=len(a);self.pos=0
        def seek(self,n):self.pos=n
        def read(self,n):
            a=self.a[self.pos:self.pos+n];self.pos+=len(a);return a
        def close(self):pass
    def render(a,params,count=HOP*2):
        stream=PhaseStream(ArrayReader(a),params);blocks=[]
        while True:
            block=stream.read(count,params)
            if not len(block):break
            blocks.append(block)
        return np.concatenate(blocks) if blocks else a[:0]
    for n in (1,17,511,512,1535,1536,1537,2048,2347,len(x)):
        a=x[:n]
        assert np.array_equal(render(a,dict(p,mix=0.)),a),('dry alignment',n)
        assert np.allclose(render(a,dict(p,crystal=0.,turbulence=0.,ionization=0.,trim=0.)),a,atol=2e-6),('neutral',n)
        assert np.allclose(render(a,p,HOP),render(a,p,HOP*4),atol=2e-6),('chunk continuity',n)
    assert np.allclose(render(x[:,:1],p),render(np.repeat(x[:,:1],2,axis=1),p)[:,:1],atol=2e-6)
    print('PASS: exact bypass, unity reconstruction, mono/stereo, partial EOF and chunk continuity.')
    def tones(freqs,amps,hops):
        t=np.arange(hops*HOP)/float(fs)
        a=sum(amp*np.sin(2*np.pi*f*t) for f,amp in zip(freqs,amps))
        return np.repeat(a[:,None],2,axis=1).astype(np.float32)
    def level(a,f):
        a=a[-24000:,0];t=np.arange(len(a))/float(fs)
        return float(abs(2*np.mean(a*np.exp(-2j*np.pi*f*t))))
    def dominant(a):
        a=a[-48000:,0];s=np.abs(np.fft.rfft(a*np.hanning(len(a))))
        return float(np.argmax(s)*fs/len(a))
    q=dict(PRESETS['Solid'],crystal=1.,lattice=220.,trim=0.)
    song=tones([530],[.35],260);f=dominant(render(song,q))
    assert abs(f-440.)<3.,f
    print('PASS: 530 Hz tone crystallizes to %.1f Hz (220 Hz lattice).'%f)
    assert np.argmax(phase_weights(.50,.95))==1 and np.argmax(phase_weights(.50,.05))==2
    for t in np.linspace(0.,1.,101):
        w=phase_weights(t,.5);assert abs(sum(w)-1.)<1e-12 and np.all(w>=0.)
    print('PASS: continuous phase fractions and pressure-controlled condensation.')
    q=dict(PRESETS['Liquid'],crystal=0.,trim=0.)
    c=PhaseCore(fs,2,q);c.process(tones([530,1800],[.3,.2],220),q)
    assert .08<np.max(np.abs(c.fluid))<1. and np.max(np.abs(c.shift))>.1
    print('PASS: bounded liquid velocity field and nonzero transport.')
    q=dict(PRESETS['Gas'],trim=0.,turbulence=1.)
    c=PhaseCore(fs,2,q);changes=[]
    for i in range(150):
        c.process(song[i*HOP:(i+1)*HOP],q)
        changes.append(c.shift[int(round(530/c.bin_hz))])
    assert np.std(changes)>.4
    print('PASS: time-varying stochastic thermal motion.')
    q=dict(PRESETS['Plasma'],turbulence=0.,ionization=1.,trim=0.)
    song2=tones([250,3100],[.35,.2],260);y=render(song2,q)
    a,b=level(y,2850.),level(y,3350.)
    assert min(a,b)>.025,(a,b)
    assert max(level(song2,2850.),level(song2,3350.))<1e-5
    print('PASS: plasma produces 2850/3350 Hz sidebands (amplitudes %.3f/%.3f).'%(a,b))
    for pr in PRESETS.values():
        left=song2[:HOP*20].copy();left[:,1]=0.
        assert not np.any(render(left,pr)[:,1]);assert not np.any(render(np.zeros_like(left),pr))
    print('PASS: stereo isolation and silent input in all states.')
    c.reset_motion();assert not np.any(c.thermal) and not np.any(c.fluid)
    core=PhaseCore(fs,2,p);start=time.monotonic();loops=400
    for i in range(loops):
        q=dict(PRESETS[STATES[i%4]])
        q.update(temperature=float(i%5)/4.,pressure=float(i%2),viscosity=float(i%3==0),crystal=float(i%2),lattice=50. if i%2 else 1000.,turbulence=1.,ionization=1.,trim=6.,mix=float(i%5)/4.)
        out=core.process(x[:HOP*2],q)
        assert np.isfinite(out).all() and np.max(np.abs(out))<=1.
    speed=(loops*HOP*2/fs)/(time.monotonic()-start)
    print('PASS: extreme live controls; %.1fx real-time DSP on this computer.'%speed)

    # Exercise actual WAV reader with an odd frame length, then fake player.
    song=np.tile(x,(55,1))[:fs*11+137]
    temp=tempfile.mkdtemp(prefix='sptf-test-')
    path=os.path.join(temp,'song.wav')
    with wave.open(path,'wb') as w:
        w.setnchannels(2);w.setsampwidth(2);w.setframerate(fs)
        w.writeframes((song*32768).astype('<i2').tobytes())
    readers=[];sinks=[]
    class Reader(WaveReader):
        def __init__(self,path):
            super().__init__(path); self.read_frames=0; readers.append(self)
        def read(self,n):
            a=super().read(n);self.read_frames+=len(a);return a
    class FakeOutput:
        def __init__(self,fs,channels,block_frames,slots):
            self.fs,self.slots=fs,slots;self.reset();sinks.append(self)
        def played(self):
            return min(self.submitted,self.base+(int((time.monotonic()-self.t)*self.fs) if self.t is not None else 0))
        def free_count(self,played): return self.slots-sum(e>played for e in self.ends)
        def schedule(self,block,end,played):
            assert end-self.submitted==len(block) and self.free_count(played)>0
            self.ends=[e for e in self.ends if e>played]+[end]
            self.submitted=end;self.blocks.append(block.copy())
        def play(self):
            if self.t is None:self.t=time.monotonic()
        def pause(self): self.base=self.played();self.t=None
        def reset(self): self.base=self.submitted=0;self.t=None;self.ends=[];self.blocks=[]
        def close(self):self.pause()
    def wait_for(pred,timeout=4.):
        limit=time.monotonic()+timeout
        while time.monotonic()<limit:
            if pred(): return
            time.sleep(.01)
        raise AssertionError('Transport timeout: '+str(transport.report))
    transport=LiveTransport(path,fs,len(song),p,reader_factory=Reader,output_factory=FakeOutput)
    transport.start()
    try:
        wait_for(lambda:transport.report['state']=='playing')
        time.sleep(.15)
        assert readers[0].read_frames<fs
        assert transport.report['lead']<.10
        transport.params(dict(p,temperature=1.,turbulence=1.),True)
        transport.pause();wait_for(lambda:transport.report['state']=='paused')
        read_count=readers[0].read_frames;time.sleep(.12)
        assert readers[0].read_frames==read_count
        transport.reset_field();wait_for(lambda:transport.field_state is not None and transport.field_state['motion']==0.)
        seek=10.*fs
        transport.seek(seek/fs);wait_for(lambda:abs(transport.report['pos']-seek/fs)<.02)
        transport.resume();wait_for(lambda:transport.report['state']=='playing')
        wait_for(lambda:transport.report['state']=='ended')
        assert abs(transport.report['pos']-len(song)/fs)<1e-8
        expected=(song[int(seek):]*32768).astype('<i2').astype(np.float32)/32768.
        assert np.array_equal(np.concatenate(sinks[0].blocks),expected)
    finally:
        transport.stop();transport.thread.join(timeout=3.);shutil.rmtree(temp,ignore_errors=True)
    assert not transport.thread.is_alive()
    print('PASS: WAV streaming, bounded lookahead, live controls, pause, reset motion, seek, resume, dry alignment and exact end of song.')


if __name__ == '__main__':
    if '--self-test' in sys.argv:
        self_test()
    elif ui is not None:
        app = FilterApp()
        app.present('fullscreen', hide_title_bar=False)
    else:
        print('Open this script in Pythonista, or use --self-test on desktop.')