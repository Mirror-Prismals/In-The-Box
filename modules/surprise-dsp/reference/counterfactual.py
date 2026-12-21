# -*- coding: utf-8 -*-
"""COUNTERFACTUAL / 2050 LIVE — Pythonista 3.

A causal, adaptive prediction/residual effect for full stereo songs.
Load MP3/WAV in Pythonista and play; all controls operate during playback.
Uses NumPy, Apple audio decoding and AVAudioEngine; no offline render.
Desktop: python CFF_2050_LIVE.py --self-test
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
MAX_MEMORY = 12.
PRESETS = {
    'Surprise': dict(focus=1., expectation=1., strictness=.48, learning=.18,
                     memory=8., forgetting=60., recurrence=1., mix=1., trim=0.),
    'Loops': dict(focus=1., expectation=1., strictness=.72, learning=.10,
                  memory=12., forgetting=120., recurrence=1., mix=1., trim=0.),
    'Expected': dict(focus=-1., expectation=1., strictness=.40, learning=.13,
                     memory=8., forgetting=60., recurrence=.9, mix=1., trim=0.),
    'Transient': dict(focus=1., expectation=1., strictness=.30, learning=.065,
                      memory=4., forgetting=15., recurrence=0., mix=1., trim=3.),
}
PARAMS = [
    ('focus', 'Expected ↔ Surprise', -1., 1., 'focus'),
    ('expectation', 'Expectation depth', 0., 1., 'percent'),
    ('strictness', 'Familiarity / strictness', 0., 1., 'percent'),
    ('learning', 'Learning response time', .035, 1.5, 'time'),
    ('memory', 'Pattern memory length', .5, MAX_MEMORY, 'time'),
    ('forgetting', 'Forgetting half-life', .5, 120., 'time'),
    ('recurrence', 'Recurring pattern influence', 0., 1., 'percent'),
    ('mix', 'Wet mix', 0., 1., 'percent'),
    ('trim', 'Wet trim', -18., 6., 'db'),
]
HELP = ('Surprise subtracts the forecast; Expected plays the forecast alone; '
        'the center plays the original. Expectation depth scales the prediction. '
        'Strictness rejects uncertain forecasts. Learning time sets how quickly '
        'confidence adapts. Memory length bounds the search for recurring waveform '
        'patterns; forgetting discounts older matches. Recurrence blends that '
        'pattern predictor with a local spectral phase predictor. Reset clears '
        'both models. Stop or seek restarts learning. Bypass keeps learning. '
        'No neural model or external service is used.')


def clamp(x, lo, hi):
    return max(lo, min(hi, x))


def stamp(seconds):
    seconds = max(0, int(seconds))
    return '%d:%02d' % (seconds // 60, seconds % 60)


def smoothstep(x):
    x=np.clip(x,0.,1.)
    return x*x*(3.-2.*x)


class SampleHistory:
    """Mirrored ring, read by age; only previously observed samples enter it."""
    def __init__(self,capacity,channels):
        self.capacity=int(capacity)
        self.data=np.zeros((2*self.capacity,channels),np.float32)
        self.total=0

    def push(self,x):
        n=len(x);i=self.total%self.capacity;k=min(n,self.capacity-i)
        self.data[i:i+k]=x[:k];self.data[i+self.capacity:i+self.capacity+k]=x[:k]
        if k<n:
            self.data[:n-k]=x[k:];self.data[self.capacity:self.capacity+n-k]=x[k:]
        self.total+=n

    def back(self,n,age=0):
        if n+age>min(self.total,self.capacity) or age<0:
            raise ValueError('History request outside available past')
        i=(self.total-age-n)%self.capacity
        return self.data[i:i+n]

    def clear(self):
        self.total=0


def correlations(history,reference):
    """Normalized multi-channel dot product at every valid window start."""
    n,m=len(history),len(reference)
    size=1 << (n-1).bit_length()
    a=np.fft.rfft(history,n=size,axis=0)
    b=np.fft.rfft(reference,n=size,axis=0)
    dot=np.fft.irfft(np.sum(a*np.conj(b),axis=1),n=size)[:n-m+1]
    power=np.sum(history.astype(np.float64)**2,axis=1)
    acc=np.concatenate(([0.],np.cumsum(power)))
    energy=np.maximum(0.,acc[m:]-acc[:-m])
    refenergy=float(np.sum(reference.astype(np.float64)**2))
    denom=np.sqrt(energy*refenergy)
    score=np.where((energy>max(refenergy*.025,1e-10))&(denom>1e-10),
                   dot/np.maximum(denom,1e-10),0.)
    return np.clip(score,-1.,1.)


class CounterfactualCore:
    """Two causal forecasts, combined as a complex predicted spectrum P.

    A local phase/magnitude continuation model learns reliability from past
    forecast errors. A waveform recurrence model matches a recent context
    against older recorded audio, then retrieves the next *historical* samples.
    No new input is read by either predictor before making its forecast.
    WOLA emits X-P (surprise) or P (expected) with aligned dry output.
    """
    def __init__(self,fs,channels,params):
        self.fs=float(fs);self.channels=channels;self.dt=HOP/self.fs
        self.p=dict(params)
        self.history=np.zeros((FFT_SIZE,channels),np.float32)
        self.ola=np.zeros_like(self.history)
        w=np.sqrt((.5-.5*np.cos(2*np.pi*np.arange(FFT_SIZE)/FFT_SIZE))/2.)
        self.win=w.astype(np.float32)[:,None]
        self.meter_normalizer=FFT_SIZE*float(np.sum(self.win*self.win))/2.
        self.f=np.fft.rfftfreq(FFT_SIZE,1./self.fs)
        self.context=max(2*HOP,int(round(.12*self.fs/HOP))*HOP)
        # Downsampled waveform only proposes candidates. Full-rate stereo
        # correlation verifies and refines every selected lag to one sample.
        self.decim=2**int(clamp(round(math.log(self.fs/1500.,2)),2,7))
        cap=int(math.ceil((MAX_MEMORY*self.fs+self.context+4*FFT_SIZE)/HOP))*HOP
        self.raw=SampleHistory(cap,channels)
        self.coarse=SampleHistory(cap//self.decim,channels)
        self.bindex=np.clip(np.searchsorted(np.geomspace(35.,max(36.,.5*self.fs),BANDS-1),self.f),0,BANDS-1)
        self.reset_model()

    def reset_model(self):
        self.raw.clear();self.coarse.clear()
        self.prev=None;self.older=None
        self.err=np.zeros(len(self.f));self.power=np.zeros(len(self.f))
        self.lag=0;self.search_count=0;self.repeat_weight=0.;self.repeat_gain=1.
        self.meter=dict(input=(0.,)*BANDS,surprise=(0.,)*BANDS,confidence=0.,lag=0.,repeat=0.)

    def _smooth(self,target):
        a=-math.expm1(-self.dt/.04)
        for k in self.p:
            old,goal=self.p[k],target[k]
            if abs(old-goal)<1e-7:self.p[k]=goal
            elif k in ('learning','memory','forgetting'):
                self.p[k]=old*math.exp(a*math.log(goal/old))
            else:self.p[k]=old+a*(goal-old)

    def _trust(self,quality):
        s=self.p['strictness'];lo=.08+.66*s;hi=.61+.38*s
        return smoothstep((quality-lo)/(hi-lo))

    def _limits(self):
        low=max(FFT_SIZE+HOP,int(.22*self.fs))
        high=min(int(self.p['memory']*self.fs),self.raw.total-self.context,
                 self.raw.capacity-self.context)
        return low,high

    def _quality(self,lag,context=None):
        m=self.context if context is None else context
        if lag<=0 or lag+m>min(self.raw.total,self.raw.capacity):return 0.,1.
        a=self.raw.back(m);b=self.raw.back(m,lag)
        aa=float(np.sum(a*a,dtype=np.float64));bb=float(np.sum(b*b,dtype=np.float64))
        if min(aa,bb)<1e-8*m:return 0.,1.
        dot=float(np.sum(a*b,dtype=np.float64))
        return clamp(dot/math.sqrt(aa*bb),0.,1.),clamp(dot/bb,.25,2.)

    def _search(self):
        lo,hi=self._limits();d=self.decim;m=self.context//d
        if hi<lo:return 0
        high=hi//d;low=int(math.ceil(lo/d))
        if high<low:return 0
        best_lag,best_score=0,0.
        if lo<=self.lag<=hi:
            q,_=self._quality(self.lag)
            best_lag,best_score=self.lag,q
            if q>.998:return self.lag
        h=self.coarse.back(m+high);ref=h[-m:]
        if float(np.mean(ref*ref))<1e-11:return 0
        corr=correlations(h,ref)[:high-low+1]
        lags=high-np.arange(len(corr))
        # Mild recency bias only for candidate selection; verification is
        # independent and forgetting also acts on the resulting trust.
        rank=corr-.04*(1.-np.exp(-lags*d/(self.fs*self.p['forgetting'])))
        ref=self.raw.back(self.context)
        for _ in range(4):
            k=int(np.argmax(rank));score=float(rank[k])
            if score<.12:break
            approx=int(lags[k])*d
            rank[max(0,k-3):min(len(rank),k+4)]=-2.
            small=max(lo,approx-d-3);large=min(hi,approx+d+3)
            raw=self.raw.back(self.context+large-small,small)
            verified=correlations(raw,ref)
            j=int(np.argmax(verified));quality=float(verified[j])
            if quality>best_score+.003 or best_lag==0:
                best_lag,best_score=large-j,quality
            if best_score>.998:break
        return best_lag if best_score>.30 else 0

    def _forecast(self):
        # Forecast the next entire analysis frame using only the previous
        # frames; the not-yet-observed HOP is never used for this estimate.
        shape=(len(self.f),self.channels)
        phase=np.zeros(shape,np.complex128)
        if self.prev is not None and self.older is not None:
            step=self.prev*np.conj(self.older)
            phase=self.prev*step/np.maximum(np.abs(step),1e-14)
        quality=np.clip(1.-np.sqrt(self.err/np.maximum(self.power,1e-12)),0.,1.)
        trust=self._trust(quality)*np.clip(self.power/1e-8,0.,1.)
        predicted=phase*trust[:,None]
        lag_before=self.lag
        self.search_count-=1
        lo,hi=self._limits()
        if self.p['recurrence']>.0005 and self.search_count<=0:
            self.lag=self._search()
            self.search_count=max(1,int(round(.105/self.dt)))
        if not lo<=self.lag<=hi or self.p['recurrence']<.0005:self.lag=0
        q,gain=self._quality(self.lag, min(self.context,4*HOP))
        desired=float(self._trust(q))*2.**(-self.lag/(self.fs*self.p['forgetting'])) if self.lag else 0.
        # Fast loss of trust when a new event breaks the old context; slow
        # growth of trust is controlled by the learning-response parameter.
        tau=min(.045,self.p['learning']) if desired<self.repeat_weight else self.p['learning']
        self.repeat_weight+=(-math.expm1(-self.dt/tau))*(desired-self.repeat_weight)
        if self.lag and self.lag!=lag_before:self.repeat_gain=gain
        else:self.repeat_gain+=(-math.expm1(-self.dt/.04))*(gain-self.repeat_gain)
        weight=self.repeat_weight*self.p['recurrence']
        if self.lag and weight>1e-6:
            frame=self.raw.back(FFT_SIZE,self.lag-HOP)
            repeat=np.fft.rfft(frame*self.win,axis=0)*self.repeat_gain
            predicted=(1.-weight)*predicted+weight*repeat
        else:weight=0.
        predicted[0]=predicted[0].real;predicted[-1]=predicted[-1].real
        return predicted,phase,weight

    def process(self,samples,target):
        samples=np.asarray(samples,dtype=np.float32)
        if samples.ndim!=2 or samples.shape[1]!=self.channels or len(samples)%HOP:
            raise ValueError('CounterfactualCore requires whole analysis hops.')
        result=np.empty_like(samples)
        for i in range(0,len(samples),HOP):
            self._smooth(target)
            prediction,local,weight=self._forecast() # strictly before observing next hop
            block=samples[i:i+HOP]
            self.history[:-HOP]=self.history[HOP:];self.history[-HOP:]=block
            spec=np.fft.rfft(self.history*self.win,axis=0)
            p=self.p;estimate=p['expectation']*prediction;residual=spec-estimate
            focus=p['focus']
            wet_spec=spec-focus*estimate if focus>=0 else (1.+focus)*spec-focus*estimate
            self.ola+=(np.fft.irfft(wet_spec,n=FFT_SIZE,axis=0)*self.win).astype(np.float32)
            wet=self.ola[:HOP]*10.**(p['trim']/20.)
            mag=np.abs(wet);over=np.maximum(mag-.88,0.)
            limited=np.where(mag>.88,np.sign(wet)*(.88+.119*over/(.119+over)),wet)
            result[i:i+HOP]=(1.-p['mix'])*self.history[:HOP]+p['mix']*limited
            self.ola[:-HOP]=self.ola[HOP:];self.ola[-HOP:]=0.
            # Only now learn from what actually arrived.
            err=np.mean(np.abs(spec-local)**2,axis=1)
            power=np.maximum(np.mean(np.abs(spec)**2,axis=1),np.mean(np.abs(local)**2,axis=1))
            a=-math.expm1(-self.dt/p['learning'])
            self.err+=a*(err-self.err);self.power+=a*(power-self.power)
            self.older,self.prev=self.prev,spec
            self.raw.push(block);self.coarse.push(block.reshape(-1,self.decim,self.channels).mean(axis=1))
            ip=np.mean(np.abs(spec)**2,axis=1);rp=np.mean(np.abs(residual)**2,axis=1)
            ib=np.bincount(self.bindex,ip,minlength=BANDS);rb=np.bincount(self.bindex,rp,minlength=BANDS)
            normalizer=self.meter_normalizer
            def bars(v):return tuple(np.clip((10.*np.log10(np.maximum(v/normalizer,1e-12))+66.)/66.,0.,1.))
            self.meter=dict(input=bars(ib),surprise=bars(rb),
                            confidence=clamp(1.-math.sqrt(float(np.sum(rp))/max(1e-12,float(np.sum(ip)))),0.,1.),
                            lag=self.lag/self.fs,repeat=float(weight))
        if not np.isfinite(result).all():raise FloatingPointError('Non-finite audio output.')
        return np.clip(result,-1.,1.,out=result)


class CounterfactualStream:
    """Align the WOLA output with the source, including the final partial hop.

    At start/seek read only N-H frames ahead, discard the initial delayed
    samples, and then feed each requested hop. At EOF feed zeros until every
    real input sample has emerged. Never render ahead by more than N-H plus
    the native playback queue. Reset/seek discards the previous model.
    """
    def __init__(self, reader, params):
        self.reader = reader
        self.core = CounterfactualCore(reader.fs,reader.channels,params)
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
        self.model = None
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

    def reset_learning(self):
        self.commands.put(('reset_learning', None))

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
                field = CounterfactualStream(reader, self.effective())
                self.model = field.core.meter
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
                        elif command == 'reset_learning':
                            field.core.reset_model()
                            self.model = field.core.meter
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
                        field = CounterfactualStream(reader, self.effective())
                        self.model = field.core.meter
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
                            self.model = field.core.meter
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
    BG, PANEL, FG, SUB, ACCENT = '#11151d', '#202936', '#f2f4f8', '#aab7cb', '#91b6ff'

    class FilterApp(ui.View):
        def __init__(self):
            super().__init__()
            self.name = 'Counterfactual / LIVE'
            self.background_color = BG
            self.params = dict(PRESETS['Surprise'])
            self.path = None
            self.fs = self.channels = self.frames = 0
            self.transport = None
            self.cursor = 0.
            self.bypass = False
            self.closed = self.loading = False
            self.seek_until = 0.
            self.workdir = tempfile.mkdtemp(prefix='cff-live-')
            self.scroll = ui.ScrollView(background_color=BG)
            self.add_subview(self.scroll)
            self.footer = ui.View(background_color=PANEL)
            self.add_subview(self.footer)
            self.heading = self.label('COUNTERFACTUAL / 2050', 24, FG, bold=True)
            self.subtitle = self.label('PREDICTION / SURPRISE', 10, ACCENT, bold=True)
            self.load = self.button('Load MP3 / WAV from Files', self.pick, primary=True)
            self.fileinfo = self.label('No song loaded', 13, SUB, lines=2)
            self.mode_label = self.label('Preset', 12, SUB, bold=True)
            self.preset = ui.SegmentedControl()
            self.preset.segments = list(PRESETS)
            self.preset.selected_index = 0
            self.preset.tint_color = ACCENT
            self.preset.action = self.choose_preset
            self.scroll.add_subview(self.preset)
            self.model_label = self.label('PREDICTION ERROR  |  LOW → HIGH', 12, ACCENT, bold=True)
            self.model_graph = ui.View(background_color=PANEL)
            self.model_graph.corner_radius = 7
            self.scroll.add_subview(self.model_graph)
            self.model_bars = []
            for j in range(BANDS):
                track = ui.View(background_color='#354151')
                strain = ui.View(background_color=ACCENT)
                fatigue = ui.View(background_color='#ef9565')
                track.add_subview(strain)
                track.add_subview(fatigue)
                self.model_graph.add_subview(track)
                self.model_bars.append((track,strain,fatigue))
            self.model_readout = self.label('Blue: input | Orange: surprise', 11, SUB, lines=2)
            self.reset_learning = self.button('Reset / forget learned patterns', self.clear_model)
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
            self.heading.font = ('<system-bold>', 19 if w < 365 else 24)
            place(self.heading, 31, 0)
            place(self.subtitle, 18, 9)
            place(self.load, 42)
            place(self.fileinfo, 38, 6)
            place(self.mode_label, 18, 3)
            place(self.preset, 34, 10)
            place(self.model_label, 17, 3)
            place(self.model_graph, 72, 3)
            bw = max(1.,(w-14.)/BANDS-3.)
            for i,(track,strain,fatigue) in enumerate(self.model_bars):
                track.frame = (7+i*(w-14.)/BANDS,6,bw,60)
                strain.frame = fatigue.frame = (0,60,bw,0)
            place(self.model_readout, 32, 5)
            place(self.reset_learning, 33, 12)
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
                        (('Surprise %d%%' % round(v*100)) if v>.001 else ('Expected %d%%' % round(-v*100)) if v<-.001 else 'Original') if scale == 'focus' else '%d%%' % round(100*v))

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

        def choose_preset(self, sender):
            if 0 <= sender.selected_index < len(PRESETS):
                self.params = dict(PRESETS[list(PRESETS)[sender.selected_index]])
                self.refresh_controls()
                self.send_parameters()

        def clear_model(self, sender):
            if self.transport:
                self.transport.reset_learning()
            else:
                self.draw_model(None)

        def draw_model(self, state):
            for i,(track,heard,surprise) in enumerate(self.model_bars):
                d=clamp(float(state['input'][i]),0.,1.) if state else 0.
                f=clamp(float(state['surprise'][i]),0.,1.) if state else 0.
                w,h=track.width,track.height
                heard.frame=(0,h*(1.-d),w*.48,h*d)
                surprise.frame=(w*.52,h*(1.-f),w*.48,h*f)
            if state:
                self.model_readout.text='%.0f%% RMS removed | %.0f%% recurrence\n%s' % (
                    100*state['confidence'],100*state['repeat'],
                    'Matched history: %.3f s ago'%state['lag'] if state['lag'] else 'Learning local spectrum / searching patterns')
            else:
                self.model_readout.text='Blue: input | Orange: surprise'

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
            self.status.text = 'Ready. Press Play to begin learning.'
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
                    self.draw_model(None)
                    if state == 'error':
                        self.show_error('Playback failed: '+r['error'])
                    else:
                        self.status.text = 'Song ended.' if state=='ended' else 'Stopped.'
                    self.refresh_buttons()
                else:
                    self.draw_model(t.model)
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


# ---------- Desktop self-test: real DSP + simulated native playback ----------
def self_test():
    fs=48000
    rng=np.random.RandomState(2050)
    p=dict(PRESETS['Loops'])
    x=rng.uniform(-.4,.4,(HOP*20,2)).astype(np.float32)
    class ArrayReader:
        def __init__(self,a):
            self.a=a;self.fs=fs;self.channels=a.shape[1];self.frames=len(a);self.pos=0
        def seek(self,n):self.pos=n
        def read(self,n):
            a=self.a[self.pos:self.pos+n];self.pos+=len(a);return a
        def close(self):pass
    def render(a,params,count=HOP*2):
        stream=CounterfactualStream(ArrayReader(a),params);blocks=[]
        while True:
            block=stream.read(count,params)
            if not len(block):break
            blocks.append(block)
        return np.concatenate(blocks) if blocks else a[:0]
    for n in (1,17,511,512,1535,1536,1537,2048,2347,len(x)):
        a=x[:n]
        assert np.array_equal(render(a,dict(p,mix=0.)),a),('dry alignment',n)
        assert np.allclose(render(a,dict(p,focus=0.)),a,atol=2e-6),('neutral',n)
        assert np.allclose(render(a,p,HOP),render(a,p,HOP*4),atol=2e-6),('chunk continuity',n)
    mono=render(x[:,:1],p)
    assert np.allclose(mono,render(np.repeat(x[:,:1],2,axis=1),p)[:,:1],atol=2e-6)
    left=x.copy();left[:,1]=0.
    assert np.max(np.abs(render(left,p)[:,1]))==0.
    print('PASS: dry and neutral alignment, mono/stereo, channel isolation, short files, partial EOF, chunk continuity.')
    # A non-FFT-bin-centred tone in each channel; no recurrence predictor.
    t=np.arange(HOP*400)/fs
    tones=np.stack((.2*np.sin(2*np.pi*530*t),.18*np.sin(2*np.pi*701*t)),axis=1).astype(np.float32)
    q=dict(p,recurrence=0.)
    y=render(tones,q);r=float(np.linalg.norm(y[-fs:])/np.linalg.norm(tones[-fs:]))
    assert r<.01
    print('PASS: local spectral prediction attenuates sustained tones by %.1f dB.'%(20*math.log10(r)))
    # A repeat with different stereo channels and a non-hop-aligned period.
    rng2=np.random.RandomState(18);n=63713;t=np.arange(n)/fs
    a=np.zeros((n,2),np.float32)
    for j,f in enumerate([170,440,92,1100,67,380,750]):
        start=int(j*n/7);end=min(n,start+int(.13*fs));tt=t[:end-start]
        env=np.exp(-tt*(15+j))*np.minimum(1,tt*250)
        a[start:end,0]+=(.32*np.sin(2*np.pi*f*tt)+.13*rng2.randn(len(tt)))*env
        a[start:end,1]+=(.26*np.sin(2*np.pi*f*tt+.42)+.11*rng2.randn(len(tt)))*env
    a+=rng2.normal(0,.012,(n,2)).astype(np.float32)
    song=np.tile(a,(6,1));song=song[:len(song)//HOP*HOP]
    start=time.monotonic();core=CounterfactualCore(fs,2,p);out=core.process(song,p)[FFT_SIZE-HOP:]
    speed=(len(song)/fs)/(time.monotonic()-start)
    ratios=[]
    for j in range(5):
        sl=slice(j*n,(j+1)*n);ratios.append(float(np.linalg.norm(out[sl])/np.linalg.norm(song[sl])))
    assert ratios[0]>.65 and ratios[2]<.03 and core.lag==n,ratios
    print('PASS: exact %d-sample repeat; residual dB by cycle: %s.'%(n,', '.join('%.1f'%(20*math.log10(r)) for r in ratios)))
    novel_song=song.copy();pos=4*n+int(.31*fs)
    novel=(rng2.randn(2500,2)*.10*np.exp(-np.arange(2500)[:,None]/800)).astype(np.float32)
    novel_song[pos:pos+len(novel)]+=novel
    out2=render(novel_song,p);sl=slice(pos,pos+len(novel))
    ratio=float(np.linalg.norm(out2[sl])/np.linalg.norm(novel))
    cosine=float(np.sum(out2[sl]*novel)/np.linalg.norm(out2[sl])/np.linalg.norm(novel))
    assert .8<ratio<1.2 and cosine>.9
    print('PASS: novel percussion RMS ratio %.3f, waveform similarity %.3f.'%(ratio,cosine))
    # Predictions and residual add back to input (no output limiting needed
    # for these low-amplitude test signals).
    expected=render(song,dict(p,focus=-1.));surprise=render(song,p)
    assert np.max(np.abs(expected+surprise-song))<2e-6
    assert float(np.linalg.norm(expected[3*n:4*n]-song[3*n:4*n])/np.linalg.norm(song[3*n:4*n]))<.03
    print('PASS: expected + surprise reconstructs original; predicted branch carries learned repeat.')
    # No future observations enter the forecast before process() advances.
    c1=CounterfactualCore(fs,2,p);c2=CounterfactualCore(fs,2,p)
    prefix=song[:3*HOP*70]
    c1.process(prefix,p);c2.process(prefix,p)
    assert np.array_equal(c1._forecast()[0],c2._forecast()[0])
    c1.reset_model();assert c1.raw.total==0 and c1.prev is None and c1.meter['lag']==0.
    assert not np.any(c1._forecast()[0])
    assert not np.any(CounterfactualCore(fs,2,p).process(np.zeros((HOP*90,2),np.float32),p))
    print('PASS: deterministic past-only forecast, reset, silence.')
    # Check sample ring across wrap, history bounds, memory and forgetting.
    h=SampleHistory(2*HOP,2);h.push(x[:HOP]);h.push(x[HOP:2*HOP]);h.push(x[2*HOP:3*HOP])
    assert np.array_equal(h.back(2*HOP),x[HOP:3*HOP])
    short=CounterfactualCore(fs,2,dict(p,memory=.5,recurrence=1.));short.process(song,short.p)
    assert short.lag<=.5*fs
    forget=CounterfactualCore(fs,2,dict(p,forgetting=.5));forget.process(song,forget.p)
    assert forget.repeat_weight<.3
    print('PASS: bounded history, memory and forgetting controls.')
    # Worst case: uncorrelated content after filling the entire search window.
    c=CounterfactualCore(fs,2,p);random=rng.normal(0,.08,(HOP*1400,2)).astype(np.float32)
    start=time.monotonic();z=c.process(random,p);random_speed=(len(random)/fs)/(time.monotonic()-start)
    assert np.isfinite(z).all() and np.max(np.abs(z))<=1.
    for i in range(100):
        q=dict(PRESETS[list(PRESETS)[i%4]])
        q.update(focus=(-1. if i%2 else 1.),expectation=float(i%2),strictness=float(i%2),
                 learning=.035 if i%3 else 1.5,memory=.5 if i%2 else 12.,forgetting=.5 if i%4 else 120.,
                 recurrence=float(i%2),mix=float((i%5)/4.),trim=6.)
        z=c.process(x[:2*HOP],q);assert np.isfinite(z).all() and np.max(np.abs(z))<=1.
    print('PASS: extremes and full history; %.1fx repeat and %.1fx uncorrelated real-time DSP.'%(speed,random_speed))

    # Exercise actual WAV reader with an odd frame length, then fake player.
    song=np.tile(x,(55,1))[:fs*11+137]
    temp=tempfile.mkdtemp(prefix='cff-test-')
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
        transport.params(dict(p,focus=-1.,expectation=.5),True)
        transport.pause();wait_for(lambda:transport.report['state']=='paused')
        read_count=readers[0].read_frames;time.sleep(.12)
        assert readers[0].read_frames==read_count
        transport.reset_learning();wait_for(lambda:transport.model['lag']==0. and transport.model['confidence']==0.)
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
    print('PASS: WAV streaming, bounded lookahead, live controls, pause, reset model, seek, resume, dry alignment and exact end of song.')


if __name__ == '__main__':
    if '--self-test' in sys.argv:
        self_test()
    elif ui is not None:
        app = FilterApp()
        app.present('fullscreen', hide_title_bar=False)
    else:
        print('Open this script in Pythonista, or use --self-test on desktop.')