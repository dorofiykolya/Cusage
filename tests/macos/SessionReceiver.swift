import AppKit

// Both instances run this executable from the same bundle. Only the output
// directory differs, so the test can tell which process received an Apple event.
final class Receiver: NSObject, NSApplicationDelegate {
    let output = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSAppleEventManager.shared().setEventHandler(
            self,
            andSelector: #selector(receive(_:withReply:)),
            forEventClass: 0x4755524c,
            andEventID: 0x4755524c
        )
        try! Data().write(to: output.appendingPathComponent("ready"))
    }

    @objc func receive(_ event: NSAppleEventDescriptor, withReply reply: NSAppleEventDescriptor) {
        guard let url = event.paramDescriptor(forKeyword: 0x2d2d2d2d)?.stringValue else { return }
        try! Data(url.utf8).write(to: output.appendingPathComponent("received"))
    }
}

let receiver = Receiver()
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
app.delegate = receiver
app.run()
