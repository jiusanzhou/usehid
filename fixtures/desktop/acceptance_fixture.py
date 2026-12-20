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
    parser.add_argument("--commands", type=Path, required=True)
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

    primary = tk.Button(canvas, text="Run", width=12)
    primary_slot = canvas.create_window(80, 170, window=primary)
    entry = tk.Entry(canvas, width=22)
    canvas.create_window(300, 170, window=entry)
    duplicate_a = tk.Button(canvas, text="Duplicate", width=10)
    canvas.create_window(80, 270, window=duplicate_a)
    duplicate_b = tk.Button(canvas, text="Duplicate", width=10)
    canvas.create_window(200, 270, window=duplicate_b)
    output = tk.Label(canvas, text="ready", foreground="white", background="#20242c")
    canvas.create_window(360, 270, window=output)
    entry.focus_set()

    counts = {"primary": 0, "duplicate": 0}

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

    def app_action(control):
        counts[control] += 1
        output.configure(text=f"{control}:{counts[control]}")
        write_record({
            "kind": "app_action",
            "title": args.title,
            "control": control,
            "count": counts[control],
            "entry": entry.get(),
            "output": output.cget("text"),
        })

    def app_text_changed(_event=None):
        output.configure(text=entry.get())
        write_record({
            "kind": "app_text",
            "title": args.title,
            "control": "entry",
            "value": entry.get(),
            "output": output.cget("text"),
        })

    primary.configure(command=lambda: app_action("primary"))
    duplicate_a.configure(command=lambda: app_action("duplicate"))
    duplicate_b.configure(command=lambda: app_action("duplicate"))
    entry.bind("<ButtonPress-1>", lambda _event: entry.focus_set(), add=True)
    entry.bind("<KeyRelease>", app_text_changed, add=True)

    args.commands.touch()
    command_lines = 0

    def apply_commands():
        nonlocal command_lines
        lines = args.commands.read_text(encoding="utf-8").splitlines()
        for line in lines[command_lines:]:
            command = json.loads(line)
            if command["kind"] == "rename":
                primary.configure(text=command["name"])
            elif command["kind"] == "move":
                canvas.coords(primary_slot, command["x"], command["y"])
            elif command["kind"] == "destroy":
                canvas.delete(primary_slot)
                primary.destroy()
            write_record({"kind": "fixture_control", "title": args.title, "operation": command})
        command_lines = len(lines)
        root.after(25, apply_commands)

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
    root.after(25, apply_commands)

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
