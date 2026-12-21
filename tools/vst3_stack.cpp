#include "host.cpp"
#include <cstdio>
#include <memory>

static void logStage(const char* name) {
    printf("%llu %s\n", (unsigned long long)GetTickCount64(), name);
    fflush(stdout);
}

static bool pump(DWORD ms) {
    const auto end = GetTickCount64()+ms;
    do {
        MSG m{};
        while (PeekMessageW(&m,nullptr,0,0,PM_REMOVE)) {
            if (m.message==WM_QUIT) return false;
            TranslateMessage(&m);
            DispatchMessageW(&m);
            if (GetTickCount64()>=end) break;
        }
        if (GetTickCount64()>=end) break;
        MsgWaitForMultipleObjects(0,nullptr,FALSE,5,QS_ALLINPUT);
    } while (GetTickCount64()<end);
    return true;
}

static int cycle(Guest& g,const char* name,int seconds) {
    // Reuse the SDK frame/handler from the actual host. Explicitly trace the
    // boundaries between controller, HWND attach, first paint and removal.
    std::unique_ptr<ViewHost,decltype(&itb_vst_editor_close)> h(new ViewHost,&itb_vst_editor_close);
    h->controller=g.controller;
    h->edit=[](void*,unsigned,double){};
    logStage("setComponentHandler");
    if(h->controller->setComponentHandler(h.get())!=kResultOk)return 10;
    logStage("createView");
    h->view=owned(h->controller->createView(ViewType::kEditor));
    if(!h->view||h->view->isPlatformTypeSupported(kPlatformTypeHWND)!=kResultTrue)return 11;
    logStage("getSize");
    ViewRect r{};
    if(h->view->getSize(&r)!=kResultOk||r.getWidth()<1||r.getHeight()<1)return 12;
    printf("Editor %d x %d\n",int(r.getWidth()),int(r.getHeight()));
    h->window=itb_guest_window(nullptr,name,r.getWidth(),r.getHeight());
    if(!h->window){printf("CreateWindow failed %lu\n",GetLastError());return 13;}
    auto w=static_cast<HWND>(h->window);
    logStage("setFrame");
    if(h->view->setFrame(h.get())!=kResultOk)return 14;
    logStage("attached");
    h->attached=h->view->attached(w,kPlatformTypeHWND)==kResultOk;
    if(!h->attached)return 15;
    logStage("show");
    ShowWindow(w,SW_SHOWNOACTIVATE);
    UpdateWindow(w);
    logStage("pump");
    double energy=0;
    Message note{0x90,62,112,0};
    for(int t=0;t<seconds*50;++t) {
        if(!pump(20)||!IsWindowVisible(w))return 16;
        for(int i=0;i<30;++i){
            int sample=(t*30+i)*32;
            float x[64],y[64];
            for(int k=0;k<32;k++)x[k*2]=x[k*2+1]=.08f*sin(.022*(sample+k));
            if(!g.run(x,y,nullptr,0,&note,!sample,120.,sample,true,32))return 17;
            for(float v:y)energy+=v*v;
        }
        if(t%50==0){
            HWND child=GetWindow(w,GW_CHILD);
            printf("tick %d child=%p energy=%.6f\n",t,(void*)child,energy);
            fflush(stdout);
        }
    }
    bool child=GetWindow(w,GW_CHILD)!=nullptr;
    logStage("removed");
    auto result=h->view->removed();
    h->attached=false;
    logStage("release frame, view and window");
    h.reset();
    pump(200);
    logStage("editor closed");
    if(result!=kResultOk)return 18;
    if(!std::isfinite(energy)||energy<=.00001)return 19;
    return child?0:20;
}

int main(int argc,char** argv) {
 SetErrorMode(SEM_FAILCRITICALERRORS|SEM_NOGPFAULTERRORBOX);
 if(argc<2)return 9;
 // Exercise editor creation in a separate process with the same FXC that
 // Live 10 ships. Never replace a DLL or change a system search path.
 bool editor=argc>=4;
 if(editor) {
    SetProcessDPIAware();
    if(FAILED(OleInitialize(nullptr)))return 21;
    if(std::string(argv[3])=="--live10" &&
       !LoadLibraryW(LR"(C:\ProgramData\Ableton\Live 10 Suite\Program\d3dcompiler_47.dll)")) {
        fprintf(stderr,"Live 10 shader compiler unavailable\n");
        return 22;
    }
 }
 struct OleGuard {bool opened; ~OleGuard(){if(opened) OleUninitialize();}} guard{editor};
 std::string error;
 auto mod=Module::create(argv[1],error);
 if(!mod){printf("%s\n",error.c_str());return 1;}
 int successes=0;
 for(auto& info:mod->getFactory().classInfos()){
    if(info.category()!=kVstAudioEffectClass || info.name().find("In The Box")==std::string::npos)continue;
    if(argc>2 && info.name().find(argv[2])==std::string::npos)continue;
    printf("Activating %s\n",info.name().c_str());fflush(stdout);
    Guest g;
    g.module=mod;
    if(!g.open(info,48000,nullptr,0,[](void*,unsigned,const char*,double,int){},nullptr)) return 2;
    MemoryStream state;
    if(g.component->getState(&state)!=kResultOk)return 3;
    if(editor){
        if(!g.controller)return 23;
        for(int attempt=0;attempt<2;++attempt){
            int result=cycle(g,info.name().c_str(),3);
            if(result)return result;
        }
    }
    double energy=0;
    Message note{0x90,62,112,0};
    for(int i=0;i<512;i++){
        float x[64],y[64];
        for(int k=0;k<32;k++) x[2*k]=x[2*k+1]=.08f*sin(.022*(32*i+k));
        if(!g.run(x,y,nullptr,0,&note,!i,120.,i*32,true,32))return 5;
        for(auto v:y)energy+=v*v;
    }
    printf("energy=%.6f latency=%u\n",energy,g.processor->getLatencySamples());fflush(stdout);
    if(!std::isfinite(energy)||energy<0.1)return 7;
    successes++;
 }
 // A real DAW keeps running after it unloads the plug-in. Leave time for
 // any stray workers to wake after FreeLibrary, even in the headless test.
 mod.reset();
 Sleep(100);
 return successes==(argc>2?1:2)?0:8;
}
