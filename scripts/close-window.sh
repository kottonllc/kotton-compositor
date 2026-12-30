#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Asks an X window to close, with the message a window manager sends for its close button. No window
# manager runs on the virtual displays the checks use, and xdotool only destroys a window. It needs
# python3 and libX11.
#
#   scripts/close-window.sh <window id>
set -euo pipefail
exec python3 -I - "$1" << 'EOF'
import ctypes
import sys


class ClientMessage(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("message_type", ctypes.c_ulong),
        ("format", ctypes.c_int),
        ("data", ctypes.c_long * 5),
        # An XEvent is 24 longs, and the library may copy all of it.
        ("rest", ctypes.c_long * 24),
    ]


x11 = ctypes.CDLL("libX11.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XInternAtom.restype = ctypes.c_ulong
x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
x11.XSendEvent.argtypes = [
    ctypes.c_void_p,
    ctypes.c_ulong,
    ctypes.c_int,
    ctypes.c_long,
    ctypes.c_void_p,
]
x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
display = x11.XOpenDisplay(None)
if not display:
    sys.exit("close-window: no display")
CLIENT_MESSAGE = 33
window = int(sys.argv[1], 0)
said = ClientMessage(type=CLIENT_MESSAGE, window=window, format=32)
said.message_type = x11.XInternAtom(display, b"WM_PROTOCOLS", 0)
said.data[0] = x11.XInternAtom(display, b"WM_DELETE_WINDOW", 0)
x11.XSendEvent(display, window, 0, 0, ctypes.byref(said))
x11.XCloseDisplay(display)
EOF
