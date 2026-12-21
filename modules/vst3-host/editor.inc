// Included by host.cpp. All view and edit-controller calls run on the editor
// thread. Native edits use exactly the same base-value path as rack sliders.
#if defined(__APPLE__) || defined(_WIN32)
#include "pluginterfaces/gui/iplugview.h"
#include <atomic>

#ifdef _WIN32
#include <windows.h>
#include <commctrl.h>
static LRESULT CALLBACK closeGuest(HWND w, UINT msg, WPARAM a, LPARAM b, UINT_PTR id, DWORD_PTR) {
    if (msg==WM_CLOSE) { ShowWindow(w,SW_HIDE); return 0; }
    if (msg==WM_NCDESTROY) RemoveWindowSubclass(w,closeGuest,id);
    return DefSubclassProc(w,msg,a,b);
}
static void itb_guest_resize(void* handle,int w,int h) {
    RECT rect={0,0,w,h};
    auto window=static_cast<HWND>(handle);
    AdjustWindowRectEx(&rect,(DWORD)GetWindowLongPtrW(window,GWL_STYLE),FALSE,0);
    SetWindowPos(window,nullptr,0,0,rect.right-rect.left,rect.bottom-rect.top,SWP_NOZORDER|SWP_NOMOVE|SWP_NOACTIVATE);
}
static void* itb_guest_window(void* parent,const char* name,int w,int h) {
    auto title=StringConvert::convert(std::string(name));
    auto win=CreateWindowExW(0,L"STATIC",reinterpret_cast<LPCWSTR>(title.c_str()),
        WS_POPUP|WS_CAPTION|WS_SYSMENU|WS_CLIPCHILDREN,CW_USEDEFAULT,CW_USEDEFAULT,w,h,
        GetAncestor(static_cast<HWND>(parent),GA_ROOT),nullptr,GetModuleHandleW(nullptr),nullptr);
    if(!win) return nullptr;
    if(!SetWindowSubclass(win,closeGuest,1,0)){DestroyWindow(win);return nullptr;}
    itb_guest_resize(win,w,h);
    return win;
}
static void* itb_guest_content(void* window){return window;}
static void itb_guest_show(void* window){ ShowWindow(static_cast<HWND>(window),SW_SHOW); }
static bool itb_guest_visible(void* window){ return IsWindowVisible(static_cast<HWND>(window)); }
static void itb_guest_close(void* window){ DestroyWindow(static_cast<HWND>(window)); }
#else
extern "C" {
void* itb_guest_window(void*,const char*,int,int);
void* itb_guest_content(void*);
void itb_guest_show(void*);
bool itb_guest_visible(void*);
void itb_guest_resize(void*,int,int);
void itb_guest_close(void*);
}
#endif

namespace {
using EditCallback=void(*)(void*,uint32,double);
struct ViewHost final : IComponentHandler, IPlugFrame {
    std::atomic<uint32> refs{1};
    void* window=nullptr;
    IPtr<IEditController> controller;
    IPtr<IPlugView> view;
    EditCallback edit=nullptr;
    void* user=nullptr;
    bool attached=false,refresh=false;
    tresult PLUGIN_API queryInterface(const TUID id,void** out) override {
        if (FUnknownPrivate::iidEqual(id,FUnknown::iid)||FUnknownPrivate::iidEqual(id,IComponentHandler::iid))
            *out=static_cast<IComponentHandler*>(this);
        else if(FUnknownPrivate::iidEqual(id,IPlugFrame::iid)) *out=static_cast<IPlugFrame*>(this);
        else {*out=nullptr;return kNoInterface;}
        addRef();
        return kResultOk;
    }
    uint32 PLUGIN_API addRef() override {return ++refs;}
    uint32 PLUGIN_API release() override {auto n=--refs;if(!n)delete this;return n;}
    tresult PLUGIN_API beginEdit(ParamID) override {return kResultOk;}
    tresult PLUGIN_API endEdit(ParamID) override {return kResultOk;}
    tresult PLUGIN_API performEdit(ParamID id,ParamValue v) override {
        if (!edit || !std::isfinite(v)) return kResultFalse;
        edit(user,id,v);return kResultOk;
    }
    tresult PLUGIN_API restartComponent(int32 flags) override {
        if(flags & kParamValuesChanged)refresh=true;
        return flags & ~kParamValuesChanged ? kNotImplemented : kResultOk;
    }
    tresult PLUGIN_API resizeView(IPlugView* owner, ViewRect* size) override {
        if (!window || !size || owner!=view.get() || size->getWidth()<1 || size->getHeight()<1) return kResultFalse;
        itb_guest_resize(window,size->getWidth(),size->getHeight());
        return owner->onSize(size);
    }
    void close(){
        edit=nullptr;
        if(view){
            if(attached)view->removed();
            view->setFrame(nullptr);
            view=nullptr;
        }
        if(controller){controller->setComponentHandler(nullptr);controller=nullptr;}
        if(window){itb_guest_close(window);window=nullptr;}
    }
    bool open(void* parent, const char* name) {
#ifdef _WIN32
        auto platform=kPlatformTypeHWND;
#else
        auto platform=kPlatformTypeNSView;
#endif
        controller->setComponentHandler(this);
        view=owned(controller->createView(ViewType::kEditor));
        if(!view || view->isPlatformTypeSupported(platform)!=kResultTrue)return false;
        ViewRect size{};
        if(view->getSize(&size)!=kResultOk || size.getWidth()<1 || size.getHeight()<1)return false;
        window=itb_guest_window(parent,name,size.getWidth(),size.getHeight());
        if(!window)return false;
        view->setFrame(this);
        attached=view->attached(itb_guest_content(window),platform)==kResultOk;
        if(attached)itb_guest_show(window);
        return attached;
    }
};
}
extern "C" {
ViewHost* itb_vst_editor(Guest* guest,void* parent,const char* name,EditCallback edit,void* user,
                         const Point* bases,size_t count) {
    if(!guest->controller || !parent)return nullptr;
    auto* host=new ViewHost;
    try {
        host->controller=guest->controller;
        host->user=user;
        host->edit=edit;
        for(size_t i=0;i<count;i++){
            auto id=bases[i].id;
            if(std::abs(host->controller->getParamNormalized(id)-bases[i].value)>1e-6)
                host->controller->setParamNormalized(id,bases[i].value);
        }
        if(host->open(parent,name))return host;
    } catch (...) {}
    host->close();host->release();
    return nullptr;
}
bool itb_vst_editor_visible(ViewHost* host) try {
    if(!itb_guest_visible(host->window))return false;
    if(host->refresh){
        host->refresh=false;
        for(int i=0;i<host->controller->getParameterCount();i++){
            ParameterInfo p{};
            if(host->controller->getParameterInfo(i,p)==kResultOk)
                host->performEdit(p.id,host->controller->getParamNormalized(p.id));
        }
    }
    return true;
} catch(...){return false;}
void itb_vst_editor_set(ViewHost* host,uint32 id,double v) try {
    host->controller->setParamNormalized(id,v);
} catch(...) {}
void itb_vst_editor_close(ViewHost* host) {
    host->close();
    host->release();
}
}
#endif
