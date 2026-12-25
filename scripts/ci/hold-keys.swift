// Holds Ctrl+Cmd for 0.6 s, as a keyboard does, and says what macOS lets this process do. With `save` it presses Cmd+S.
// For scripts/ci/live-macos.sh.
import ApplicationServices
import Foundation

print("accessibility \(AXIsProcessTrusted()), may listen \(CGPreflightListenEventAccess()), may post \(CGPreflightPostEventAccess())")
let source = CGEventSource(stateID: .hidSystemState)
func key(_ code: CGKeyCode, _ down: Bool, _ flags: CGEventFlags) {
    let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)!
    event.type = .flagsChanged
    event.flags = flags
    event.post(tap: .cghidEventTap)
    usleep(30_000)
}
let (control, command): (CGKeyCode, CGKeyCode) = (59, 55)
if CommandLine.arguments.contains("save") {
    for down in [true, false] {
        let s = CGEvent(keyboardEventSource: source, virtualKey: 1, keyDown: down)!
        s.flags = .maskCommand
        s.post(tap: .cghidEventTap)
        usleep(30_000)
    }
    exit(0)
}
key(control, true, .maskControl)
key(command, true, [.maskControl, .maskCommand])
usleep(600_000)
key(command, false, .maskControl)
key(control, false, [])
