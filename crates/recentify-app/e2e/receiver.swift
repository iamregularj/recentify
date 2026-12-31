// E2E 테스트의 수신 창: 편집 메뉴(⌘V)가 있는 일반 앱처럼 동작하는 텍스트 뷰. 내용이 바뀔 때마다 파일에 남긴다.
// 사용: receiver <출력 파일> <초>
import AppKit

final class Delegate: NSObject, NSTextViewDelegate {
    let out: String
    init(out: String) { self.out = out }
    func textDidChange(_ n: Notification) {
        try? (n.object as! NSTextView).string.write(toFile: out, atomically: true, encoding: .utf8)
    }
}

let args = CommandLine.arguments
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let main = NSMenu()
let editItem = NSMenuItem(); main.addItem(NSMenuItem()); main.addItem(editItem)
let edit = NSMenu(title: "Edit")
edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
editItem.submenu = edit
app.mainMenu = main
let win = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 560, height: 120), styleMask: [.titled], backing: .buffered, defer: false)
win.title = "Recentify TEST RECEIVER"
let tv = NSTextView(frame: win.contentView!.bounds)
tv.isRichText = false
tv.isAutomaticQuoteSubstitutionEnabled = false
tv.isAutomaticDashSubstitutionEnabled = false
tv.isAutomaticTextReplacementEnabled = false
tv.string = "앞[]뒤"
tv.setSelectedRange(NSRange(location: 2, length: 0))
let d = Delegate(out: args[1])
tv.delegate = d
win.contentView!.addSubview(tv)
win.makeKeyAndOrderFront(nil)
win.makeFirstResponder(tv)
app.activate(ignoringOtherApps: true)
print("ready pid=\(getpid())"); fflush(stdout)
DispatchQueue.main.asyncAfter(deadline: .now() + (Double(args[2]) ?? 6)) { exit(0) }
app.run()
