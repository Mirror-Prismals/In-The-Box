// The rack and its guests have independent VST3 lifetimes. Nothing here uses
// the DAW's editor, plug-in registry, transport threads or audio graph.
#include "public.sdk/source/vst/hosting/module.h"
#include "public.sdk/source/vst/hosting/hostclasses.h"
#include "public.sdk/source/vst/hosting/plugprovider.h"
#include "public.sdk/source/vst/hosting/eventlist.h"
#include "public.sdk/source/vst/hosting/parameterchanges.h"
#include "public.sdk/source/vst/hosting/processdata.h"
#include "public.sdk/source/vst/utility/stringconvert.h"
#include "public.sdk/source/common/memorystream.h"
#include "pluginterfaces/vst/ivstmidicontrollers.h"
#include "pluginterfaces/vst/ivstprocesscontext.h"
#include <array>
#include <algorithm>
#include <cmath>
#include <unordered_map>
#include <vector>
#include <cstring>

namespace {
using namespace Steinberg;
using namespace Steinberg::Vst;
using Module = VST3::Hosting::Module;
using Info = VST3::Hosting::ClassInfo;
constexpr int block = 32;
constexpr int maxState = 8 << 20;
using List = void (*)(void*,const char*,const char*);
using Param = void (*)(void*,uint32,const char*,double,int32);

// One shared application outlives all PlugProviders, including instances
// belonging to separate tracks in the outer host.
IPtr<HostApplication> application() {
    static auto app = [] {
        auto a = owned(new HostApplication);
        PluginContextFactory::instance().setPluginContext(a);
        return a;
    }();
    return app;
}
bool audioClass(const Info& info) {
    // Reject a renamed copy of this rack too (including its other exports).
    for (const auto* id : {"MiraInTheBoxFX01","MiraInTheBoxIN01"}) {
        if (!std::memcmp(info.ID().data(),id,16)) return false;
    }
    // On Windows VST3 UIDs use COM byte ordering.
    for (const auto* id : {"ariMnIhTeBoxFX01","ariMnIhTeBoxIN01"}) {
        if (!std::memcmp(info.ID().data(),id,16)) return false;
    }
    return info.category()==kVstAudioEffectClass;
}
struct Point { uint32 id; int32 offset; double value; };
struct Message { int32 status, note, velocity, offset; };

// The SDK example linearly searches all active queues for every point.
// Index known IDs up front. A full recall of a synth with thousands of
// controllers then costs one pass, including the first audio block.
struct Changes final : ParameterChanges {
    std::unordered_map<ParamID,int32> index;
    void prepare(int32 count) {
        setMaxParameters(count);
        for(auto& q:queues) {
            int32 at=0;
            for(int j=0;j<block;++j) q->addPoint(j,0.,at);
            q->clear();
        }
    }
    IParamValueQueue* PLUGIN_API addParameterData(const ParamID& id,int32& at) override {
        auto it=index.find(id);
        if(it==index.end())return nullptr;
        at=it->second;
        if(at>=0 && at<usedQueueCount && queues[at]->getParameterId()==id)return queues[at].get();
        if(usedQueueCount>=int32(queues.size()))return nullptr;
        it->second=at=usedQueueCount++;
        queues[at]->clear();
        queues[at]->setParamID(id);
        return queues[at].get();
    }
};
struct Guest {
    Module::Ptr module;
    IPtr<PlugProvider> provider;
    IPtr<IComponent> component;
    IPtr<IEditController> controller;
    FUnknownPtr<IAudioProcessor> processor;
    HostProcessData data;
    EventList events{256};
    Changes changes;
    ProcessContext clock{};
    std::array<std::array<ParamID,130>,16> midiMap{};
    bool active=false, processing=false, instrument=false;
    uint32 latency=0, tail=0;

    ~Guest() {
        if (processing) processor->setProcessing(false);
        if (active) component->setActive(false);
        data.unprepare();
    }
    bool open(const Info& info, double rate, const uint8_t* bytes, size_t size, Param param, void* user) {
        application();
        const auto factory=module->getFactory();
        provider=owned(new PlugProvider(factory,info,true));
        if (!provider->initialize()) return false;
        component=owned(provider->getComponent());
        controller=owned(provider->getController());
        if (!component) return false;
        processor=FUnknownPtr<IAudioProcessor>(component);
        if (!processor || processor->canProcessSampleSize(kSample32)!=kResultTrue) return false;
        if (size) {
            if (!bytes || size>maxState) return false;
            MemoryStream state(const_cast<uint8_t*>(bytes),size);
            if (component->setState(&state)!=kResultOk) return false;
            state.seek(0,IBStream::kIBSeekSet,nullptr);
            if (controller) controller->setComponentState(&state);
        }
        const int inputs=component->getBusCount(kAudio,kInput);
        const int outputs=component->getBusCount(kAudio,kOutput);
        if (inputs<0 || inputs>64 || outputs<1 || outputs>64) return false;
        instrument=inputs==0;
        for (const auto& category : info.subCategories()) if (category=="Instrument") instrument=true;
        for (auto dir : {kInput,kOutput}) {
            const int buses=dir==kInput?inputs:outputs;
            for (int i=0;i<buses;++i) {
                BusInfo bus{};
                if (component->getBusInfo(kAudio,dir,i,bus)!=kResultOk ||
                    bus.channelCount<1 || bus.channelCount>64 || (!i && bus.channelCount>2)) return false;
                component->activateBus(kAudio,dir,i,i==0);
            }
        }
        if (component->getBusCount(kEvent,kInput)>0) component->activateBus(kEvent,kInput,0,true);
        ProcessSetup setup{kRealtime,kSample32,block,rate};
        if (processor->setupProcessing(setup)!=kResultOk || !data.prepare(*component,block,kSample32)) return false;
        if (data.numOutputs<1 || data.outputs[0].numChannels<1) return false;
        int count=controller ? controller->getParameterCount() : 0;
        if (count<0 || count>16384) return false;
        for (auto& ch:midiMap) ch.fill(kNoParamId);
        if (controller) {
            FUnknownPtr<IMidiMapping> mapping(controller);
            if (mapping) for (int ch=0;ch<16;++ch) for (int key=0;key<130;++key) {
                ParamID id;
                if (mapping->getMidiControllerAssignment(0,ch,key,id)==kResultOk && id!=kNoParamId) {
                    midiMap[ch][key]=id;
                    changes.index.emplace(id,-1);
                }
            }
        }

        for (int i=0;i<count;++i) {
            ParameterInfo p{};
            if (controller->getParameterInfo(i,p)!=kResultOk ||
                (p.flags & (ParameterInfo::kIsReadOnly|ParameterInfo::kIsHidden))) continue;
            changes.index.emplace(p.id,-1);
            p.title[127]=0;
            const auto title=StringConvert::convert(p.title);
            const auto v=controller->getParamNormalized(p.id);
            param(user,p.id,title.c_str(),std::isfinite(v)?std::clamp(v,0.,1.):0.,p.stepCount);
        }
        // Reserve queue storage before processing any samples. A route can
        // send one point per sample and MIDI can add controller changes.
        changes.prepare(count+256);
        clock.sampleRate=rate;
        if (component->setActive(true)!=kResultOk) return false;
        active=true;
        auto ok=processor->setProcessing(true);
        if (ok!=kResultOk && ok!=kNotImplemented) return false;
        processing=true;
        latency=processor->getLatencySamples();
        tail=processor->getTailSamples();
        return latency<=65536;
    }
    void change(ParamID id,int offset,double value) {
        int32 index=0;
        auto* queue=changes.addParameterData(id,index);
        if (queue) queue->addPoint(offset,value,index);
    }
    bool run(const float* in,float* out,const Point* points,size_t n,const Message* midi,size_t m,
             double tempo,int64_t position,bool playing,int frames) {
        if(frames<1 || frames>block)return false;
        changes.clearQueue();
        events.clear();
        for (size_t i=0;i<n;++i) change(points[i].id,points[i].offset,points[i].value);
        for (size_t i=0;i<m;++i) {
            const auto& msg=midi[i];
            const int type=msg.status&240;
            const int ch=msg.status&15;
            Event e{};
            e.sampleOffset=msg.offset;
            e.flags=Event::kIsLive;
            if (type==0x90 && msg.velocity>0) {
                e.type=Event::kNoteOnEvent;
                e.noteOn.channel=ch; e.noteOn.pitch=msg.note;
                e.noteOn.velocity=msg.velocity/127.f; e.noteOn.noteId=-1;
            } else if (type==0x80 || type==0x90) {
                e.type=Event::kNoteOffEvent;
                e.noteOff.channel=ch; e.noteOff.pitch=msg.note;
                e.noteOff.velocity=msg.velocity/127.f; e.noteOff.noteId=-1;
            } else {
                const int key=type==0xe0?129:msg.note;
                if (key>=0 && key<130 && midiMap[ch][key]!=kNoParamId)
                    change(midiMap[ch][key],msg.offset,msg.velocity/(type==0xe0?16383.:127.));
                continue;
            }
            events.addEvent(e);
        }
        for (int b=0;b<data.numInputs;++b) {
            auto& bus=data.inputs[b];
            bus.silenceFlags=b?~uint64(0):0;
            for (int c=0;c<bus.numChannels;++c) {
                auto* x=bus.channelBuffers32[c];
                for (int i=0;i<frames;++i)
                    x[i]=b?0.f:(bus.numChannels==1?(in[2*i]+in[2*i+1])*.5f:in[2*i+c]);
            }
        }
        for(int b=0;b<data.numOutputs;++b) {
            auto& bus=data.outputs[b];
            bus.silenceFlags=0;
            for(int c=0;c<bus.numChannels;++c) std::fill_n(bus.channelBuffers32[c],frames,0.f);
        }
        clock.tempo=tempo;
        clock.projectTimeSamples=position;
        clock.state=ProcessContext::kTempoValid | (playing?ProcessContext::kPlaying:0);
        data.inputEvents=&events;
        data.inputParameterChanges=&changes;
        data.processContext=&clock;
        data.numSamples=frames;
        data.processMode=kRealtime;
        data.symbolicSampleSize=kSample32;
        if (processor->process(data)!=kResultOk) return false;
        const auto& bus=data.outputs[0];
        for (int i=0;i<frames;++i) for(int c=0;c<2;++c) {
            const int ch=std::min(c,bus.numChannels-1);
            const float v=(bus.silenceFlags & (uint64(1)<<ch)) ? 0.f : bus.channelBuffers32[ch][i];
            if (!std::isfinite(v)) return false;
            out[2*i+c]=v;
        }
        return true;
    }
};
}
extern "C" {
bool itb_vst_list(const char* path, List cb, void* user) try {
    if (!path) {
        for(const auto& p:Module::getModulePaths()) cb(user,p.c_str(),"");
        return true;
    }
    std::string err;
    auto mod=Module::create(path,err);
    if (!mod) return false;
    for (const auto& info:mod->getFactory().classInfos()) if(audioClass(info))
        cb(user,info.ID().toString().c_str(),info.name().c_str());
    return true;
} catch (...) {return false;}

Guest* itb_vst_open(const char* path,const char* uid,double rate,const uint8_t* bytes,size_t size,
                    Param param,void* user,uint32* meta) try {
    std::string err;
    auto g=std::make_unique<Guest>();
    g->module=Module::create(path,err);
    if (!g->module) return nullptr;
    for (const auto& info:g->module->getFactory().classInfos()) {
        if (!audioClass(info) || info.ID().toString()!=uid) continue;
        if (!g->open(info,rate,bytes,size,param,user)) return nullptr;
        meta[0]=g->latency; meta[1]=g->tail; meta[2]=g->instrument;
        return g.release();
    }
    return nullptr;
} catch (...) {return nullptr;}
void itb_vst_close(Guest* g) { delete g; }
void itb_vst_reset(Guest* g) try {
    g->processor->setProcessing(false);
    g->processor->setProcessing(true);
} catch (...) {}
bool itb_vst_run(Guest* g,const float* in,float* out,const Point* points,size_t n,const Message* midi,
                 size_t m,double tempo,int64_t position,bool playing,int frames) try {
    return g->run(in,out,points,n,midi,m,tempo,position,playing,frames);
} catch (...) {return false;}
void itb_vst_save(Guest* g,void(*receive)(void*,const uint8_t*,size_t),void* user) try {
    MemoryStream s;
    if (g->component->getState(&s)==kResultOk && s.getSize()>0 && s.getSize()<=maxState)
        receive(user,reinterpret_cast<const uint8_t*>(s.getData()),s.getSize());
} catch (...) {}
}
#include "editor.inc"
