#import <AppKit/AppKit.h>
#import <Metal/Metal.h>

// The timeline editor is a child of Mirror's window and follows its focus.
extern "C" void* itb_summer_overlay(double* width, double* height) {
    if (![NSThread isMainThread] || MTLCreateSystemDefaultDevice() == nil) return nullptr;
    NSView *root=(NSApp.keyWindow ?: NSApp.mainWindow).contentView;
    if (!root) return nullptr;
    NSView *view=[[NSView alloc] initWithFrame:root.bounds];
    view.autoresizingMask=NSViewWidthSizable|NSViewHeightSizable;
    [root addSubview:view positioned:NSWindowAbove relativeTo:nil];
    *width=root.bounds.size.width; *height=root.bounds.size.height;
    return (__bridge_retained void*)view;
}
extern "C" void itb_remove_summer_overlay(void* raw) {
    NSView *view=(__bridge_transfer NSView*)raw;
    [view removeFromSuperview];
}

// Optional AppKit host message. Older Mirror releases keep their regular
// editor window behavior. No host symbols or plug-in ABI changes required.
@interface NSWindow (MirrorStockTextInput)
- (void)mirrorStockEditor:(NSView *)view wantsTextInput:(BOOL)typing;
@end

extern "C" void itb_stock_text_input(uintptr_t raw, bool typing) {
    if (!raw || ![NSThread isMainThread]) return;
    NSView *view = (__bridge NSView *)(void *)raw;
    NSWindow *window = view.window;
    if ([window respondsToSelector:@selector(mirrorStockEditor:wantsTextInput:)]) {
        [window mirrorStockEditor:view wantsTextInput:typing];
    }
}

extern "C" bool itb_stock_resize(uintptr_t raw, uint32_t width, uint32_t height) {
    NSView* parent = (__bridge NSView*)(void*)raw;
    if (![NSThread isMainThread] || !parent.window) return false;
    [parent.window setContentSize:NSMakeSize(width, height)];
    return true;
}

extern "C" void itb_summer_position(void* raw, double progress) {
    NSView *view=(__bridge NSView*)raw;
    NSView *root=view.superview;
    NSRect frame=root.bounds;
    frame.origin.y+=(root.isFlipped?1:-1)*frame.size.height*(1-progress);
    view.frame=frame;
    for(NSView* child in view.subviews){
        child.autoresizingMask=NSViewWidthSizable|NSViewHeightSizable;
        if(!NSEqualRects(child.frame, view.bounds)) child.frame=view.bounds;
    }
}

// The guest owns the contents. We own the window and the rack owns its lifetime.
// Hitting Close only hides it until the rack has called IPlugView::removed.
extern "C" void *itb_guest_window(void *raw, const char *name, int w, int h) {
    if (![NSThread isMainThread]) return nullptr;
    NSWindow *parent=((__bridge NSView *)raw).window;
    if (!parent) return nullptr;
    NSPanel *panel=[[NSPanel alloc] initWithContentRect:NSMakeRect(0,0,w,h)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
        backing:NSBackingStoreBuffered defer:NO];
    panel.releasedWhenClosed=NO;
    panel.title=[NSString stringWithUTF8String:name] ?: @"VST3";
    panel.hidesOnDeactivate=NO;
    [panel setFrameTopLeftPoint:NSMakePoint(NSMidX(parent.frame)-w*0.5, NSMaxY(parent.frame)-38)];
    [parent addChildWindow:panel ordered:NSWindowAbove];
    return (__bridge_retained void*)panel;
}
extern "C" void *itb_guest_content(void *window) {
    return (__bridge void*)((__bridge NSPanel*)window).contentView;
}
extern "C" void itb_guest_show(void *window) { [(__bridge NSPanel*)window makeKeyAndOrderFront:nil]; }
extern "C" bool itb_guest_visible(void *window) { return [(__bridge NSPanel*)window isVisible]; }
extern "C" void itb_guest_resize(void *window, int w, int h) {
    [(__bridge NSPanel*)window setContentSize:NSMakeSize(w,h)];
}
extern "C" void itb_guest_close(void *window) {
    NSPanel *panel=(__bridge_transfer NSPanel*)window;
    [panel.parentWindow removeChildWindow:panel];
    [panel orderOut:nil];
    [panel close];
}
