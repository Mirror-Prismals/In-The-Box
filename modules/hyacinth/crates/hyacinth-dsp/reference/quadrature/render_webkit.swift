import Cocoa
import WebKit
let app=NSApplication.shared
let web=WKWebView(frame:NSRect(x:0,y:0,width:100,height:100))
let html=try String(contentsOfFile:CommandLine.arguments[1],encoding:.utf8)
web.loadHTMLString(html,baseURL:nil)
var tries=0
Timer.scheduledTimer(withTimeInterval:0.2,repeats:true){timer in
 tries+=1
 web.evaluateJavaScript("window.result || null"){value,error in
  if let value=value as? String {try? value.write(toFile:CommandLine.arguments[2],atomically:true,encoding:.utf8);timer.invalidate();exit(0)}
 }
 if tries>150{fputs("Web Audio fixture timed out\n",stderr);exit(1)}
}
RunLoop.main.run()
