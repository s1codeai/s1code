import AppKit

func s1_keep_popup_focus() {
    _ = NotificationCenter.default.addObserver(forName: NSWindow.didResizeNotification, object: nil, queue: nil) { note in
        guard let panel = note.object as? NSPanel, panel.initialFirstResponder == nil,
              NSStringFromClass(type(of: panel)) == "NshPopupPanel" else { return }
        panel.initialFirstResponder = panel.contentView
    }
}
