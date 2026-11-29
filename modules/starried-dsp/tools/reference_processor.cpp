#include "Processor.h"
#include "State.h"
#include "public.sdk/source/common/memorystream.h"
#include "public.sdk/source/vst/hosting/hostclasses.h"
#include "public.sdk/source/vst/hosting/parameterchanges.h"
#include <fstream>
#include <stdexcept>
using namespace Steinberg;using namespace Steinberg::Vst;
void require(bool b,const char*s){if(!b)throw std::runtime_error(s);}
template<class Sample> struct Host {
    HostApplication application;
    starried::Processor processor;
    std::vector<Sample> inputL,inputR,outputL,outputR;
    Sample* inputs[2]{};
    Sample* outputs[2]{};
    AudioBusBuffers ib{},ob{};
    ProcessData data{};
    bool active=false,initialized=false;
    Host(size_t block,double sr,const starried::Values& state,int channels=2,bool inPlace=false)
      : inputL(block),inputR(block),outputL(block),outputR(block) {
        require(processor.initialize(&application)==kResultOk,"processor initialize");
        initialized=true;
        SpeakerArrangement input=channels==1?SpeakerArr::kMono:SpeakerArr::kStereo;
        SpeakerArrangement output=SpeakerArr::kStereo;
        require(processor.setBusArrangements(&input,1,&output,1)==kResultOk,"mono/stereo input to stereo output arrangement");
        MemoryStream stream;
        require(starried::writeState(&stream,state),"serialize initial state");
        stream.seek(0,IBStream::kIBSeekSet,nullptr);
        require(processor.setState(&stream)==kResultOk,"restore initial state");
        ProcessSetup setup{};
        setup.sampleRate=sr;setup.maxSamplesPerBlock=static_cast<int32>(block);
        setup.symbolicSampleSize=sizeof(Sample)==4?kSample32:kSample64;
        setup.processMode=kRealtime;
        require(processor.setupProcessing(setup)==kResultOk,"processor prepare");
        require(processor.setActive(true)==kResultOk,"processor activate");
        require(processor.setProcessing(true)==kResultOk,"processor start");
        active=true;
        inputs[0]=inputL.data();inputs[1]=inputR.data();
        outputs[0]=inPlace?inputL.data():outputL.data();
        outputs[1]=inPlace?inputR.data():outputR.data();
        ib.numChannels=channels;ob.numChannels=2;
        if constexpr(sizeof(Sample)==4) {
            ib.channelBuffers32=inputs;ob.channelBuffers32=outputs;
        } else {
            ib.channelBuffers64=inputs;ob.channelBuffers64=outputs;
        }
        data.numInputs=data.numOutputs=1;data.inputs=&ib;data.outputs=&ob;
        data.numSamples=static_cast<int32>(block);data.symbolicSampleSize=setup.symbolicSampleSize;
    }
    ~Host() {
        if(active){processor.setProcessing(false);processor.setActive(false);}
        if(initialized)processor.terminate();
    }
    void process(size_t count=0) {
        if(count)data.numSamples=static_cast<int32>(count);
        require(processor.process(data)==kResultOk,"process audio");
    }
    void zero() {
        std::fill(inputL.begin(),inputL.end(),Sample{});
        std::fill(inputR.begin(),inputR.end(),Sample{});
        ib.silenceFlags=3;
    }
    void tone(size_t offset,size_t count) {
        ib.silenceFlags=0;
        for(size_t n=0;n<count;++n) {
            // The float cast makes both precision tests receive identical audio.
            inputL[n]=static_cast<Sample>(static_cast<float>(.17*std::sin((n+offset)*.113)));
            inputR[n]=static_cast<Sample>(static_cast<float>(.13*std::cos((n+offset)*.079)));
        }
    }
};

int main(int argc,char**argv){std::ofstream o(argv[1],std::ios::binary);for(double sr:{8000.,48000.,96000.}){
auto v=starried::defaultValues();Host<double> h(1,sr,v);uint32_t noise=120;
for(int i=0;i<18000;++i){
if(i==2000){v[starried::QFlux]=.71;v[starried::CDrive]=.8;v[starried::THeat]=.9;}
if(i==4000){v[starried::OrderSlot0]=1.;v[starried::OrderSlot1]=0.;v[starried::OrderSlot2]=.5;}
if(i==6000){v[starried::BranchEnabled1]=0.;v[starried::TWet]=.82;}
if(i==8000){v[starried::Bypass]=1.;}
if(i==10000){v[starried::Bypass]=0.;for(int j=0;j<3;j++)v[starried::BranchEnabled0+j]=0.;}
if(i==12000){for(int j=0;j<3;j++)v[starried::BranchEnabled0+j]=1.;}
if(i==14000){v[starried::QPattern]=100000./4294967295.;v[starried::TPattern]=900000./4294967295.;}
if(i>0&&i%2000==0){MemoryStream s;require(starried::writeState(&s,v),"write");s.seek(0,IBStream::kIBSeekSet,nullptr);require(h.processor.setState(&s)==kResultOk,"setstate");}
if(i==16000){h.processor.setActive(true);}
noise^=noise<<13;noise^=noise>>17;noise^=noise<<5;h.inputL[0]=.3*sin(i*.039)+.06*(noise/2147483648.-1);h.inputR[0]=.4*cos(i*.047);
h.process();if(i%17==0){o.write((char*)&h.outputL[0],8);o.write((char*)&h.outputR[0],8);}
}}
}
