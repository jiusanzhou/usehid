#!/usr/bin/env python3
"""Development-only desktop acceptance fixture; never used by normal tests."""

import argparse
import json
import os
from pathlib import Path
import signal
import tkinter as tk


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--title", required=True)
    parser.add_argument("--ready", type=Path, required=True)
    parser.add_argument("--events", type=Path, required=True)
    args = parser.parse_args()

    root = tk.Tk()
    root.title(args.title)
    root.geometry("480x320+120+120")
    root.configure(background="#20242c")
    canvas = tk.Canvas(root, highlightthickness=0, background="#20242c")
    canvas.pack(fill=tk.BOTH, expand=True)
    canvas.create_rectangle(32, 32, 160, 120, fill="#ff5f56", outline="")
    canvas.create_rectangle(192, 32, 320, 120, fill="#27c93f", outline="")
    canvas.create_rectangle(352, 32, 448, 120, fill="#0080ff", outline="")
    label = tk.Label(canvas, text="useHID test-owned fixture", foreground="white", background="#20242c")
    canvas.create_window(240, 220, window=label)
    label.focus_set()

    def write_record(entry):
        with args.events.open("a", encoding="utf-8") as file:
            file.write(json.dumps(entry, sort_keys=True) + "\n")

    def record(kind, event):
        write_record({
            "kind": kind,
            "title": args.title,
            "x": getattr(event, "x", None),
            "y": getattr(event, "y", None),
            "key": getattr(event, "keysym", None),
            "char": getattr(event, "char", None),
            "button": getattr(event, "num", None),
            "delta": getattr(event, "delta", None),
            "width": getattr(event, "width", None),
            "height": getattr(event, "height", None),
        })

    def close():
        write_record({"kind": "close", "title": args.title})
        root.destroy()

    root.bind("<ButtonPress>", lambda event: record("button", event))
    root.bind("<ButtonRelease>", lambda event: record("button_release", event))
    root.bind("<KeyPress>", lambda event: record("key", event))
    root.bind("<KeyRelease>", lambda event: record("key_release", event))
    root.bind("<FocusIn>", lambda event: record("focus_in", event))
    root.bind("<FocusOut>", lambda event: record("focus_out", event))
    root.bind("<MouseWheel>", lambda event: record("scroll", event))
    root.bind("<Configure>", lambda event: record("configure", event))
    root.protocol("WM_DELETE_WINDOW", close)

    def announce():
        root.update_idletasks()
        args.ready.write_text(
            json.dumps(
                {
                    "pid": os.getpid(),
                    "title": args.title,
                    "native_id": str(root.winfo_id()),
                    "geometry": root.winfo_geometry(),
                }
            ),
            encoding="utf-8",
        )

    def stop():
        root.after(0, root.destroy)

    signal.signal(signal.SIGTERM, lambda _signum, _frame: stop())
    root.after(500, announce)
    root.mainloop()


if __name__ == "__main__":
    main()
