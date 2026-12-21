fn main() {
    build_vst3_host();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-lib=framework=Metal");
        cc::Build::new().cpp(true).file("src/native_view.mm").flag("-fobjc-arc").compile("itb_native_view");
        println!("cargo:rerun-if-changed=src/native_view.mm");
    }

}

// Use the same Steinberg SDK checkout as Mirror. No DAW or JUCE host
// implementation is linked into the plug-in.
fn build_vst3_host() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let sdk = std::path::Path::new("support/Audio/Plugins/vendor/vst3sdk");
    let platform = match os.as_str() {
        "macos" => "mac.mm",
        "windows" => "win32.cpp",
        "linux" => "linux.cpp",
        _ => panic!("VST3 hosting requires a desktop target"),
    };
    let mut b = cc::Build::new();
    b.cpp(true).std("c++17").include(sdk).define("RELEASE", "1").define("NDEBUG", "1")
        .flag_if_supported("-fvisibility=hidden").warnings(false)
        .file("modules/vst3-host/host.cpp");
    if os=="windows" {
        b.define("NOMINMAX",None).define("UNICODE",None).define("_UNICODE",None);
    }
    for file in "base/source/baseiids.cpp base/source/fbuffer.cpp base/source/fdebug.cpp
 base/source/fdynlib.cpp base/source/fobject.cpp base/source/fstreamer.cpp
 base/source/fstring.cpp base/source/timer.cpp base/source/updatehandler.cpp
 base/thread/source/fcondition.cpp base/thread/source/flock.cpp
 pluginterfaces/base/conststringtable.cpp pluginterfaces/base/coreiids.cpp
 pluginterfaces/base/funknown.cpp pluginterfaces/base/ustring.cpp
 public.sdk/source/common/commoniids.cpp public.sdk/source/common/commonstringconvert.cpp
 public.sdk/source/common/openurl.cpp public.sdk/source/common/readfile.cpp
 public.sdk/source/common/memorystream.cpp
 public.sdk/source/vst/vstpresetfile.cpp public.sdk/source/vst/utility/stringconvert.cpp
 public.sdk/source/vst/hosting/connectionproxy.cpp public.sdk/source/vst/hosting/eventlist.cpp
 public.sdk/source/vst/hosting/hostclasses.cpp public.sdk/source/vst/hosting/module.cpp
 public.sdk/source/vst/hosting/parameterchanges.cpp public.sdk/source/vst/hosting/pluginterfacesupport.cpp
 public.sdk/source/vst/hosting/plugprovider.cpp public.sdk/source/vst/hosting/processdata.cpp
 public.sdk/source/vst/vstinitiids.cpp".split_whitespace() {
        b.file(sdk.join(file));
    }
    let mut native = cc::Build::new();
    native.cpp(true).std("c++17").include(sdk).define("RELEASE", "1").define("NDEBUG", "1")
        .flag_if_supported("-fvisibility=hidden").warnings(false);
    if os=="macos" { native.flag("-fobjc-arc"); }
    if os=="windows" {native.define("NOMINMAX",None).define("UNICODE",None).define("_UNICODE",None);}
    for part in ["common/threadchecker","common/systemclipboard","vst/hosting/module"] {
        native.file(sdk.join(format!("public.sdk/source/{part}_{platform}")));
    }
    b.compile("itb_vst_host");
    native.compile("itb_vst_platform");
    // MinGW resolves static libraries in order. The SDK module loader
    // references known-folder GUIDs supplied by libuuid.
    if os == "windows" {
        for library in ["ole32","user32","shell32","shlwapi","uuid","version","comctl32"] {
            println!("cargo:rustc-link-lib={library}");
        }
    }
    println!("cargo:rerun-if-changed=modules/vst3-host");
    println!("cargo:rerun-if-changed={}",sdk.display());
}
