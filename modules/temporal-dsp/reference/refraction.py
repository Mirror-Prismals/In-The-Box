# -*- coding: utf-8 -*-
"""TEMPORAL REFRACTION / 2050 LIVE — Pythonista 3.
Live frequency-dependent time bending. Load MP3/WAV from Files and move
controls during playback. NumPy + native iOS audio. Standalone song player,
not AUv3 or microphone processing. Desktop: python TRF_2050_LIVE.py --self-test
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
MAX_DENSITY = 1.5
PRESETS = {
    'Prism': dict(density=.16, dispersion=.9, curvature=.0, compression=.12,
                  recombine=.05, tide=0., rate=.24, mix=1., trim=-2.),
    'Shatter': dict(density=.65, dispersion=.98, curvature=.35, compression=0.,
                    recombine=.0, tide=0., rate=.24, mix=1., trim=-4.),
    'Reverse': dict(density=.40, dispersion=-.93, curvature=-.25, compression=.05,
                    recombine=.12, tide=0., rate=.24, mix=1., trim=-3.),
    'Liquid': dict(density=.48, dispersion=.78, curvature=.0, compression=.32,
                   recombine=.20, tide=.38, rate=.36, mix=1., trim=-4.),
}
PARAMS = [
    ('density', 'Temporal density', 0., MAX_DENSITY, 'delay'),
    ('dispersion', 'Dispersion / direction', -1., 1., 'direction'),
    ('curvature', 'Delay curvature', -1., 1., 'curve'),
    ('compression', 'Attack compression', 0., 1., 'percent'),
    ('recombine', 'Early recombination', 0., 1., 'percent'),
    ('tide', 'Time turbulence', 0., 1., 'percent'),
    ('rate', 'Turbulence rate', .05, 2., 'lograte'),
    ('mix', 'Wet mix', 0., 1., 'percent'),
    ('trim', 'Wet trim', -18., 6., 'db'),
]
HELP = ('Density sets maximum extra travel time. Positive dispersion makes bass late; '
        'negative makes treble late. Curvature bends the time gradient. Attack compression '
        'pulls the bands together on transients. Recombination blends in the early wave. '
        'Turbulence makes the delay field ripple. Moving delays produces intentional pitch '
        'glides; rate limiting prevents read-head jumps. Neutralize sets dispersion and '
        'turbulence to zero. Bypass retains short analysis/queue latency, not wet delays. '
        'Seek clears delay history. End of song drains a bounded delay tail.')


def clamp(x, lo, hi):
    return max(lo, min(hi, x))


def stamp(seconds):
    seconds = max(0, int(seconds))
    return '%d:%02d' % (seconds // 60, seconds % 60)


class RefractionCore:
    """Complementary WOLA band bank feeding causal fractional delay lines.
    Band signals are independent but use a shared stereo time law. Zero delay
    reconstructs the original after fixed analysis alignment. Read-head motion
    is continuous, with samplewise ramps; variable delay causes Doppler glides.
    """
    def __init__(self, fs, channels, params):
        self.fs, self.channels = float(fs), channels
        self.dt = HOP/self.fs
        self.p = dict(params)
        self.history = np.zeros((FFT_SIZE, channels), dtype=np.float32)
        self.ola = np.zeros((BANDS, FFT_SIZE, channels), dtype=np.float32)
        w = np.sqrt((.5-.5*np.cos(2*np.pi*np.arange(FFT_SIZE)/FFT_SIZE))/2.)
        self.win = w.astype(np.float32)[:,None]
        self.centers = np.geomspace(max(45.,2*self.fs/FFT_SIZE),self.fs*.46,BANDS)
        bins = np.arange(FFT_SIZE//2+1)*self.fs/FFT_SIZE
        u = np.interp(np.log(np.maximum(bins,self.centers[0])),np.log(self.centers),np.arange(BANDS))
        left = np.floor(u).astype(np.intp)
        frac = u-left
        frac = frac*frac*(3.-2.*frac)
        masks = np.zeros((BANDS,len(bins)),np.float32)
        k = np.arange(len(bins))
        masks[left,k] = 1.-frac
        masks[np.minimum(left+1,BANDS-1),k] += frac
        self.masks = masks[:,:,None]
        self.ringlen = int(math.ceil(MAX_DENSITY*self.fs))+HOP+4
        self.ring = np.zeros((BANDS,self.ringlen,channels),np.float32)
        self.write = 0
        self.bi = np.arange(BANDS,dtype=np.intp)[:,None]
        self.steps = np.arange(HOP,dtype=np.intp)
        self.ramp = (self.steps+1.)/HOP
        self.u = np.linspace(0.,1.,BANDS)
        self.previous_mag = None
        self.onset = 0.
        self.phase = 0.
        self.delay = self.delay_law(self.p,0.,0.)
        self.meter = dict(delays=tuple(self.delay/self.fs),energy=(0.,)*BANDS,spread=float(np.ptp(self.delay)/self.fs))

    def delay_law(self,p,onset,phase):
        x = 1.-self.u if p['dispersion']>=0 else self.u
        curve = x**(2.**(2.*p['curvature']))
        ripple = np.sin(phase+2.4*np.pi*self.u)*np.sin(np.pi*self.u)**.7
        shape = np.clip(abs(p['dispersion'])*curve+.4*p['tide']*ripple,0.,1.)
        shape *= 1.-.88*p['compression']*onset
        return p['density']*self.fs*shape

    def _smooth(self,target):
        a = -math.expm1(-self.dt/.035)
        for k in self.p:
            v = self.p[k]+a*(target[k]-self.p[k])
            self.p[k] = target[k] if abs(v-target[k])<1e-7 else v

    def _delay_bands(self,band,goal):
        # Limit delay velocity: the causal read head never runs backward.
        delta = np.clip(goal-self.delay,-1.35*HOP,.88*HOP)
        delays = self.delay[:,None]+delta[:,None]*self.ramp
        self.delay += delta
        slots = (self.write+self.steps)%self.ringlen
        self.ring[:,slots,:] = band
        pos = self.write+self.steps[None,:]-delays
        base = np.floor(pos).astype(np.intp)
        frac = (pos-base).astype(np.float32)[:,:,None]
        a = self.ring[self.bi,base%self.ringlen,:]
        b = self.ring[self.bi,(base+1)%self.ringlen,:]
        out = a+frac*(b-a)
        self.write = (self.write+HOP)%self.ringlen
        return np.sum(out,axis=0)

    def tail_frames(self,params):
        if params['mix']<=1e-6 or params['recombine']>=1.-1e-6:
            return 0
        actual = float(np.max(self.delay))
        goal = params['density']*self.fs*min(1.,abs(params['dispersion'])+.4*params['tide'])
        n = max(actual,goal)
        return int(math.ceil(n))+2 if n>.01 else 0

    def process(self,samples,target):
        samples = np.asarray(samples,dtype=np.float32)
        if samples.ndim!=2 or samples.shape[1]!=self.channels or len(samples)%HOP:
            raise ValueError('RefractionCore requires whole analysis hops.')
        result = np.empty_like(samples)
        for i in range(0,len(samples),HOP):
            self._smooth(target)
            p = self.p
            self.history[:-HOP] = self.history[HOP:]
            self.history[-HOP:] = samples[i:i+HOP]
            spec = np.fft.rfft(self.history*self.win,axis=0)
            mag = np.sqrt(np.mean(np.abs(spec)**2,axis=1))
            flux = 0. if self.previous_mag is None else float(np.sum(np.maximum(mag-self.previous_mag,0.)))/(float(np.sum(mag))+1e-12)
            self.previous_mag = mag
            self.onset = max(clamp((flux-.10)/.6,0.,1.),self.onset*math.exp(-self.dt/.18))
            self.phase = (self.phase+2.*math.pi*p['rate']*self.dt)%(2.*math.pi)
            goal = self.delay_law(p,self.onset,self.phase)
            bands = np.fft.irfft(self.masks*spec[None,:,:],n=FFT_SIZE,axis=1)
            self.ola += (bands*self.win[None,:,:]).astype(np.float32)
            early = self.history[:HOP]
            delayed = self._delay_bands(self.ola[:,:HOP,:],goal)
            wet = (delayed+p['recombine']*(early-delayed))*10.**(p['trim']/20.)
            magwet = np.abs(wet)
            over = np.maximum(magwet-.88,0.)
            limited = np.where(magwet>.88,np.sign(wet)*(.88+.119*over/(.119+over)),wet)
            result[i:i+HOP] = (1.-p['mix'])*early+p['mix']*limited
            power = np.mean(self.ola[:,:HOP,:]**2,axis=(1,2))
            meter = np.clip((10.*np.log10(np.maximum(power,1e-12))+65.)/65.,0.,1.)
            self.meter = dict(delays=tuple(self.delay/self.fs),energy=tuple(meter),spread=float(np.ptp(self.delay)/self.fs))
            self.ola[:,:-HOP,:] = self.ola[:,HOP:,:]
            self.ola[:,-HOP:,:] = 0.
        if not np.isfinite(result).all():
            raise FloatingPointError('Non-finite audio output.')
        return np.clip(result,-1.,1.,out=result)


class RefractionStream:
    """Align fixed WOLA latency, then drain bounded causal wet delay tail."""
    def __init__(self,reader,params):
        self.reader = reader
        self.core = RefractionCore(reader.fs,reader.channels,params)
        self.pending = 0
        self.eof = False
        self.tail_added = False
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
        if count%HOP:
            raise ValueError('Streaming requests must be hop aligned.')
        raw = self._read(count)
        self.pending += len(raw)
        if self.eof and not self.tail_added:
            self.pending += self.core.tail_frames(params)
            self.tail_added = True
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
        self.spectrum = None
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
                field = RefractionStream(reader, self.effective())
                self.spectrum = field.core.meter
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
                        field = RefractionStream(reader, self.effective())
                        self.spectrum = field.core.meter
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
                            self.spectrum = field.core.meter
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
                    pos = min(self.frames,origin+played)/fs
                    lead = (submitted-played)/fs
                    state = 'paused' if paused else ('playing' if started else 'starting')
                    if not paused and eof and (not started or played >= submitted):
                        if drain_time is None:
                            drain_time = now
                        # Allow the native mixer / hardware a short drain.
                        if now-drain_time >= .12:
                            state = 'ended'
                            pos = min(self.frames,origin+submitted)/fs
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
    BG, PANEL, FG, SUB, ACCENT = '#11151d', '#202936', '#f2f4f8', '#aab7cb', '#6ed5f0'

    class FilterApp(ui.View):
        def __init__(self):
            super().__init__()
            self.name = 'Temporal Refraction / LIVE'
            self.background_color = BG
            self.params = dict(PRESETS['Prism'])
            self.path = None
            self.fs = self.channels = self.frames = 0
            self.transport = None
            self.cursor = 0.
            self.bypass = False
            self.closed = self.loading = False
            self.seek_until = 0.
            self.workdir = tempfile.mkdtemp(prefix='trf-live-')
            self.scroll = ui.ScrollView(background_color=BG)
            self.add_subview(self.scroll)
            self.footer = ui.View(background_color=PANEL)
            self.add_subview(self.footer)
            self.heading = self.label('REFRACTION / 2050 LIVE', 24, FG, bold=True)
            self.subtitle = self.label('FREQUENCY-DEPENDENT TIME BENDING', 10, ACCENT, bold=True)
            self.load = self.button('Load MP3 / WAV from Files', self.pick, primary=True)
            self.fileinfo = self.label('No song loaded', 13, SUB, lines=2)
            self.mode_label = self.label('Preset', 12, SUB, bold=True)
            self.preset = ui.SegmentedControl()
            self.preset.segments = list(PRESETS)
            self.preset.selected_index = 0
            self.preset.tint_color = ACCENT
            self.preset.action = self.choose_preset
            self.scroll.add_subview(self.preset)
            self.spectrum_label = self.label('TRAVEL TIME  |  BASS → TREBLE', 12, ACCENT, bold=True)
            self.spectrum_graph = ui.View(background_color=PANEL)
            self.spectrum_graph.corner_radius = 7
            self.scroll.add_subview(self.spectrum_graph)
            self.spectrum_bars = []
            for j in range(BANDS):
                track = ui.View(background_color='#354151')
                source = ui.View(background_color=ACCENT)
                warped = ui.View(background_color='#f2b66b')
                track.add_subview(source)
                track.add_subview(warped)
                self.spectrum_graph.add_subview(track)
                self.spectrum_bars.append((track,source,warped))
            self.spectrum_readout = self.label('Cyan: delay | Amber: band energy', 11, SUB)
            self.release = self.button('Neutralize / flatten time field', self.release_field)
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
            place(self.spectrum_label, 17, 3)
            place(self.spectrum_graph, 72, 3)
            bw = max(1.,(w-14.)/BANDS-3.)
            for i,(track,source,warped) in enumerate(self.spectrum_bars):
                track.frame = (7+i*(w-14.)/BANDS,6,bw,60)
                source.frame = warped.frame = (0,60,bw,0)
            place(self.spectrum_readout, 17, 5)
            place(self.release, 33, 12)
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
                        '%d ms' % round(1000*v) if scale == 'delay' else
                        '%.2f Hz' % v if scale == 'lograte' else
                        '%+.0f%%' % (100*v) if scale == 'curve' else
                        '%+.1f dB' % v if scale == 'db' else
                        ('Treble late %d%%' % round(-100*v) if v<-.005 else 'Bass late %d%%' % round(100*v) if v>.005 else 'Flat') if scale == 'direction' else '%d%%' % round(100*v))

        def refresh_controls(self):
            for key, (_, _, sl, lo, hi, scale) in self.controls.items():
                v = self.params[key]
                sl.value = math.log(v/lo)/math.log(hi/lo) if scale in ('log','lograte') else (v-lo)/(hi-lo)
                self.parameter_label(key)

        def send_parameters(self):
            if self.transport:
                self.transport.params(self.params, self.bypass)

        def change_parameter(self, sender):
            key = sender.name
            _, _, _, lo, hi, scale = self.controls[key]
            self.params[key] = lo*(hi/lo)**sender.value if scale in ('log','lograte') else lo+(hi-lo)*sender.value
            self.parameter_label(key)
            self.send_parameters()

        def choose_preset(self, sender):
            if 0 <= sender.selected_index < len(PRESETS):
                self.params = dict(PRESETS[list(PRESETS)[sender.selected_index]])
                self.refresh_controls()
                self.send_parameters()

        def release_field(self, sender):
            self.params['dispersion'] = self.params['tide'] = 0.
            self.refresh_controls()
            self.send_parameters()

        def draw_spectrum(self,state):
            for i,(track,source,warped) in enumerate(self.spectrum_bars):
                d = clamp(float(state['delays'][i])/MAX_DENSITY,0.,1.) if state else 0.
                e = clamp(float(state['energy'][i]),0.,1.) if state else 0.
                w,h = track.width,track.height
                source.frame = (0,h*(1.-d),w*.64,h*d)
                warped.frame = (w*.68,h*(1.-e),w*.32,h*e)
            if state:
                self.spectrum_readout.text = 'Time spread %.0f ms | Max %.0f ms' % (1000*state['spread'],1000*max(state['delays']))
            else:
                self.spectrum_readout.text = 'Cyan: delay (0–1500 ms) | Amber: energy'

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
            self.status.text = 'Ready. Press Play and bend the timing.'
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
                    self.draw_spectrum(None)
                    if state == 'error':
                        self.show_error('Playback failed: '+r['error'])
                    else:
                        self.status.text = 'Song ended.' if state=='ended' else 'Stopped.'
                    self.refresh_buttons()
                else:
                    self.draw_spectrum(t.spectrum)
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
    p=dict(PRESETS['Prism'],density=.3,dispersion=1.,curvature=0.,compression=0.,recombine=0.,tide=0.,trim=0.)
    x=rng.uniform(-.3,.3,(HOP*20,2)).astype(np.float32)
    class ArrayReader:
        def __init__(self,a,rate=fs):
            self.a=a;self.fs=rate;self.channels=a.shape[1];self.frames=len(a);self.pos=0
        def read(self,n):
            a=self.a[self.pos:self.pos+n];self.pos+=len(a);return a
        def seek(self,n): self.pos=n
        def close(self): pass
    def render(a,params,count=HOP*2,rate=fs):
        stream=RefractionStream(ArrayReader(a,rate),params)
        blocks=[]
        while True:
            b=stream.read(count,params)
            if not len(b):break
            blocks.append(b)
        return np.concatenate(blocks) if blocks else a[:0]
    for n in (1,17,511,512,1535,1536,1537,2048,2347,len(x)):
        a=x[:n]
        assert np.array_equal(render(a,dict(p,mix=0.)),a),('dry',n)
        assert np.allclose(render(a,dict(p,dispersion=0.)),a,atol=2e-6),('unity',n)
        assert np.allclose(render(a,p,HOP),render(a,p,HOP*4),atol=2e-6),('continuity',n)
    print('PASS: exact dry alignment, neutral reconstruction, partial EOF, delay tails, block continuity.')
    for rate in (44100,48000):
        t=np.arange(int(.18*rate))/float(rate)
        f_list=(100.,500.,3000.,9000.)
        for sign in (1.,-1.):
            measured=[]
            for f in f_list:
                a=np.zeros((int(.5*rate),1),np.float32)
                packet=.22*np.sin(2*np.pi*f*t)*np.sin(np.pi*t/.18)**2
                i=int(.08*rate);a[i:i+len(packet),0]=packet
                y=render(a,dict(p,dispersion=sign),rate=rate)[:,0]
                centroid=lambda z: float(np.dot(np.arange(len(z))/rate,z*z)/np.sum(z*z))
                delay=centroid(y)-centroid(a[:,0]); measured.append(delay)
                expected=.3*(1.-np.clip(math.log(f/max(45.,2*rate/FFT_SIZE))/math.log((rate*.46)/max(45.,2*rate/FFT_SIZE)),0.,1.))
                if sign<0:expected=.3-expected
                assert abs(delay-expected)<.025,(rate,f,sign,delay,expected)
            assert np.all(np.diff(measured)*sign<-.03),measured
            print('  %d Hz, %s: %s ms for %s Hz' %(rate,'bass late' if sign>0 else 'treble late',[round(v*1000) for v in measured],f_list))
    print('PASS: measured frequency-dependent travel times, both directions.')
    stereo=np.column_stack((x[:,0],-.7*x[:,0]))
    y=render(stereo,p)
    assert np.allclose(y[:,1],-.7*y[:,0],atol=2e-6)
    core=RefractionCore(fs,2,p)
    core.delay[:]=123.25
    impulses=np.zeros((BANDS,HOP,2),np.float32);impulses[0,0,:]=[.4,-.2]
    y=core._delay_bands(impulses,core.delay.copy())
    assert np.allclose(y[123:125,0],[.3,.1],atol=1e-6)
    assert np.allclose(y[:,1],-.5*y[:,0],atol=1e-6)
    assert np.count_nonzero(y[:,0])==2
    a=core.delay_law(dict(p,compression=1.),1.,0.)
    b=core.delay_law(p,0.,0.)
    assert np.max(a)<.13*np.max(b)
    t=np.arange(2400)/fs
    a=np.zeros((fs//10,1),np.float32)
    a[-len(t):,0]=.2*np.sin(2*np.pi*100*t)*np.sin(np.pi*t/.05)**2
    y=render(a,p)
    assert len(y)>len(a)+fs*.29 and np.max(np.abs(y[len(a):]))>.09
    print('PASS: stereo phase, fractional delay, compression law, audible EOF tail.')
    core=RefractionCore(fs,2,p);start=time.monotonic();loops=320
    for i in range(loops):
        q=dict(PRESETS[list(PRESETS)[i%4]])
        q.update(density=1.5 if i%2 else 0.,dispersion=-1. if i%3 else 1.,curvature=-1. if i%4 else 1.,compression=float(i%2),tide=float(i%3==0),rate=2.,trim=6.,mix=float(i%5)/4.)
        y=core.process(x[:HOP*2],q)
        assert np.isfinite(y).all() and np.max(np.abs(y))<=1.
        assert np.all(core.delay>=0.) and np.all(core.delay<=1.5*fs+1e-6)
    speed=(loops*HOP*2/fs)/(time.monotonic()-start)
    print('PASS: extreme live sweeps and ring wrap; DSP %.1fx real time on this computer.'%speed)
    for _ in range(int((MAX_DENSITY*fs+FFT_SIZE)/(HOP*2))+4):
        y=core.process(np.zeros((HOP*2,2),np.float32),p)
    assert np.max(np.abs(y))==0.

    # Exercise actual WAV reader with an odd frame length, then fake player.
    song=np.tile(x,(55,1))[:fs*11+137]
    temp=tempfile.mkdtemp(prefix='trf-test-')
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
        transport.params(dict(p,dispersion=-1.,density=.9),True)
        transport.pause();wait_for(lambda:transport.report['state']=='paused')
        read_count=readers[0].read_frames;time.sleep(.12)
        assert readers[0].read_frames==read_count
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
    print('PASS: WAV streaming, bounded lookahead, live controls, pause, seek, resume, dry alignment and exact end of song.')


if __name__ == '__main__':
    if '--self-test' in sys.argv:
        self_test()
    elif ui is not None:
        app = FilterApp()
        app.present('fullscreen', hide_title_bar=False)
    else:
        print('Open this script in Pythonista, or use --self-test on desktop.')