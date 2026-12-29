import AppKit
let a = CommandLine.arguments
func windows() -> [[String: Any]] { CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? [] }
func click(_ p: CGPoint, _ right: Bool = false) {
    let b: CGMouseButton = right ? .right : .left
    CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: p, mouseButton: b)?.post(tap: .cghidEventTap); usleep(250_000)
    CGEvent(mouseEventSource: nil, mouseType: right ? .rightMouseDown : .leftMouseDown, mouseCursorPosition: p, mouseButton: b)?.post(tap: .cghidEventTap); usleep(80_000)
    CGEvent(mouseEventSource: nil, mouseType: right ? .rightMouseUp : .leftMouseUp, mouseCursorPosition: p, mouseButton: b)?.post(tap: .cghidEventTap); usleep(200_000)
}
switch a[1] {
case "list":
    let pid = Int(a[2])!
    for w in windows() where w["kCGWindowOwnerPID"] as? Int == pid { print(w["kCGWindowNumber"]!, "layer", w["kCGWindowLayer"]!, w["kCGWindowBounds"]!) }
    print("frontmost", NSWorkspace.shared.frontmostApplication?.localizedName ?? "none", "trusted", AXIsProcessTrusted())
// at LEVEL DX DY: click relative to the top left of this process's window at that level; negative DX counts from the right.
case "at", "right", "hover":
    let pid = Int(a[2])!, level = Int(a[3])!
    guard let w = windows().first(where: { $0["kCGWindowOwnerPID"] as? Int == pid && $0["kCGWindowLayer"] as? Int == level }),
          let b = CGRect(dictionaryRepresentation: w["kCGWindowBounds"] as! CFDictionary) else { print("no window at level", level); exit(0) }
    let dx = Double(a[4])!, dy = Double(a[5])!
    let p = CGPoint(x: dx < 0 ? b.maxX + dx : b.minX + dx, y: b.minY + dy)
    print(a[1], p)
    if a[1] == "hover" { CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap); usleep(400_000) } else { click(p, a[1] == "right") }
case "item", "ritem":
    let xs = windows().filter { $0["kCGWindowLayer"] as? Int == 25 }.compactMap { CGRect(dictionaryRepresentation: $0["kCGWindowBounds"] as! CFDictionary) }.filter { $0.minY < 5 && $0.minX > 200 }
    if let b = xs.min(by: { $0.minX < $1.minX }) { print("item at", b); click(CGPoint(x: b.midX, y: b.midY), a[1] == "ritem") } else { print("no item") }
case "abs": click(CGPoint(x: Double(a[2])!, y: Double(a[3])!))
case "key":
    for down in [true, false] { CGEvent(keyboardEventSource: nil, virtualKey: UInt16(a[2])!, keyDown: down)?.post(tap: .cghidEventTap); usleep(60_000) }
default: break
}
