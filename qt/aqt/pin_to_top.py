# Copyright: Ankitects Pty Ltd and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

"""Keep Anki's window on top, and grade cards while another app has focus.

The feature is off by default. When it is enabled, the main window is kept
above other windows and a low-level Windows keyboard hook watches for the
four shortcuts configured here, so the card Anki is showing can be graded,
flipped or replayed without leaving whatever else is in front. Again and Good
are only taken while the answer side is up, so a card is never graded unseen;
the flip shortcut shows it. A shortcut can be a key or a mouse button; a
low-level mouse hook is added only when one of them uses a mouse button. The
hooks only swallow a shortcut while the reviewer is up; at any other time the
input is passed on untouched.

Caps Lock can be held as a modifier, e.g. "Caps+1". While the reviewer is up
and a shortcut uses it, the hook keeps Caps Lock presses to itself; a tap with
nothing else pressed is replayed on release so Caps Lock still toggles.

The number pad is a separate set of keys: its 3 is "Num3" and is not answered
by the 3 in the number row, and the same goes for its Enter, its operators and
the navigation keys it doubles as while Num Lock is off.

On platforms other than Windows the window still stays on top, but there is
no supported backend for the system-wide keys, so they are left to Anki's
in-app shortcuts.

Settings live in the profile manager's meta table, so they stay on this
computer and are never synced. Set ANKI_DISABLE_GLOBAL_ANSWER_KEYS=1 to keep
the hook from being installed.
"""

from __future__ import annotations

import os
import sys
from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, Literal

import aqt
from aqt.qt import *
from aqt.utils import disable_help_button, tr

if TYPE_CHECKING:
    import aqt.main
    import aqt.profiles

Action = Literal["again", "good", "show_answer", "replay"]

ACTIONS: tuple[Action, ...] = ("again", "good", "show_answer", "replay")

# ease passed to the reviewer for the two grading actions
ACTION_EASES: dict[str, Literal[1, 2, 3, 4]] = {"again": 1, "good": 3}

DEFAULT_KEYS: dict[Action, str] = {
    "again": "Ctrl+Alt+1",
    "good": "Ctrl+Alt+3",
    "show_answer": "Ctrl+Alt+Space",
    "replay": "Ctrl+Alt+R",
}


# Settings
######################################################################


@dataclass
class PinToTopSettings:
    # keep the window on top, and intercept the keys below
    enabled: bool = False
    # action -> portable key sequence text, e.g. "Ctrl+Alt+1"
    keys: dict[Action, str] = field(default_factory=lambda: dict(DEFAULT_KEYS))

    @classmethod
    def from_json(cls, data: dict[str, Any]) -> PinToTopSettings:
        stored = data.get("keys") or {}
        if "good" not in stored and isinstance(stored.get("easy"), str):
            # the second grading action was Easy in earlier builds; keep the
            # binding the user chose for it
            stored = {**stored, "good": stored["easy"]}
        keys: dict[Action, str] = {}
        for action in ACTIONS:
            key = stored.get(action, DEFAULT_KEYS[action])
            keys[action] = key if isinstance(key, str) else DEFAULT_KEYS[action]
        return cls(enabled=bool(data.get("enabled", False)), keys=keys)

    def to_json(self) -> dict[str, Any]:
        return {"enabled": self.enabled, "keys": dict(self.keys)}


def load_settings(pm: aqt.profiles.ProfileManager) -> PinToTopSettings:
    return PinToTopSettings.from_json(pm.pin_to_top_settings())


def save_settings(pm: aqt.profiles.ProfileManager, settings: PinToTopSettings) -> None:
    pm.set_pin_to_top_settings(settings.to_json())


# Shortcut parsing
######################################################################

# Windows constants
WH_KEYBOARD_LL = 13
WH_MOUSE_LL = 14
HC_ACTION = 0
WM_KEYDOWN = 0x0100
WM_SYSKEYDOWN = 0x0104
KEYEVENTF_KEYUP = 0x0002
# set on a low-level keyboard event that came from an extended key
LLKHF_EXTENDED = 0x0001

WM_LBUTTONDOWN = 0x0201
WM_LBUTTONUP = 0x0202
WM_RBUTTONDOWN = 0x0204
WM_RBUTTONUP = 0x0205
WM_MBUTTONDOWN = 0x0207
WM_MBUTTONUP = 0x0208
WM_XBUTTONDOWN = 0x020B
WM_XBUTTONUP = 0x020C
XBUTTON1 = 0x0001
XBUTTON2 = 0x0002

VK_LBUTTON = 0x01
VK_RBUTTON = 0x02
VK_MBUTTON = 0x04
VK_XBUTTON1 = 0x05
VK_XBUTTON2 = 0x06
VK_SHIFT = 0x10
VK_CONTROL = 0x11
VK_MENU = 0x12
VK_CAPITAL = 0x14
VK_LWIN = 0x5B
VK_RWIN = 0x5C

VK_CLEAR = 0x0C
VK_RETURN = 0x0D
VK_PRIOR = 0x21
VK_NEXT = 0x22
VK_END = 0x23
VK_HOME = 0x24
VK_LEFT = 0x25
VK_UP = 0x26
VK_RIGHT = 0x27
VK_DOWN = 0x28
VK_INSERT = 0x2D
VK_DELETE = 0x2E
VK_NUMPAD0 = 0x60
VK_MULTIPLY = 0x6A
VK_ADD = 0x6B
VK_SEPARATOR = 0x6C
VK_SUBTRACT = 0x6D
VK_DECIMAL = 0x6E
VK_DIVIDE = 0x6F

# Tags the Caps Lock taps we replay, so the hook lets them through.
INJECTED_MARKER = 0x414E4B49

Modifier = Literal["ctrl", "alt", "shift", "meta", "caps"]

# The virtual keys each modifier is read from. Windows reports the left and
# right pair through these, so one check covers both sides. Caps Lock is not
# here: its presses can be swallowed, so the hook tracks it itself.
MODIFIER_KEYS: dict[Modifier, tuple[int, ...]] = {
    "ctrl": (VK_CONTROL,),
    "alt": (VK_MENU,),
    "shift": (VK_SHIFT,),
    "meta": (VK_LWIN, VK_RWIN),
}

MODIFIER_NAMES: dict[str, Modifier] = {
    "ctrl": "ctrl",
    "control": "ctrl",
    "alt": "alt",
    "opt": "alt",
    "option": "alt",
    "shift": "shift",
    "meta": "meta",
    "win": "meta",
    "cmd": "meta",
    "caps": "caps",
    "capslock": "caps",
}

# mouse button name -> the virtual key Windows uses for it
MOUSE_BUTTONS: dict[str, int] = {
    "leftclick": VK_LBUTTON,
    "rightclick": VK_RBUTTON,
    "middleclick": VK_MBUTTON,
    "mouse4": VK_XBUTTON1,
    "mouse5": VK_XBUTTON2,
}

MOUSE_CODES = frozenset(MOUSE_BUTTONS.values())

# Taking every left or right click would leave the mouse unusable, so these
# two only count with a modifier held.
BUTTONS_NEEDING_MODIFIER = frozenset((VK_LBUTTON, VK_RBUTTON))

# low-level mouse message -> (virtual key, is a press); the X buttons are
# told apart by the mouse data, see _mouse_button()
MOUSE_MESSAGES: dict[int, tuple[int, bool]] = {
    WM_LBUTTONDOWN: (VK_LBUTTON, True),
    WM_LBUTTONUP: (VK_LBUTTON, False),
    WM_RBUTTONDOWN: (VK_RBUTTON, True),
    WM_RBUTTONUP: (VK_RBUTTON, False),
    WM_MBUTTONDOWN: (VK_MBUTTON, True),
    WM_MBUTTONUP: (VK_MBUTTON, False),
}

# key sequence name -> virtual key code, for the keys that are not a plain
# letter, digit or piece of punctuation, and that the number pad does not
# share. Spaces are ignored in a name, so "Num Lock" lands here too.
NAMED_KEYS: dict[str, int] = {
    "space": 0x20,
    "tab": 0x09,
    "backtab": 0x09,
    "backspace": 0x08,
    "esc": 0x1B,
    "escape": 0x1B,
    "numlock": 0x90,
    "scrolllock": 0x91,
    "pause": 0x13,
    "print": 0x2C,
    "printscreen": 0x2C,
}

# "Num" + name -> virtual key code, for the number pad keys Windows gives a
# code of their own, so they are told apart from the main keyboard's twin by
# the code alone. The pad's digits are handled in _numpad_key().
NUMPAD_KEYS: dict[str, int] = {
    "*": VK_MULTIPLY,
    "+": VK_ADD,
    ",": VK_SEPARATOR,
    "-": VK_SUBTRACT,
    ".": VK_DECIMAL,
    "/": VK_DIVIDE,
    # the pad's 5 with Num Lock off; it is on no other key
    "clear": VK_CLEAR,
}

# The keys the number pad reports under the same virtual key as a key on the
# main keyboard: Enter, and the navigation keys the pad doubles as while Num
# Lock is off. Only the extended-key flag of a low-level keyboard event tells
# those apart - the main keyboard's navigation block sets it and the pad does
# not, while for Enter it is the pad's that sets it. Name -> the virtual key,
# and the flag the main keyboard's key carries; the pad's twin, spelled
# "Num" + name, needs the other value.
SHARED_KEYS: dict[str, tuple[int, bool]] = {
    "return": (VK_RETURN, False),
    "enter": (VK_RETURN, False),
    "ins": (VK_INSERT, True),
    "insert": (VK_INSERT, True),
    "del": (VK_DELETE, True),
    "delete": (VK_DELETE, True),
    "home": (VK_HOME, True),
    "end": (VK_END, True),
    "pgup": (VK_PRIOR, True),
    "pageup": (VK_PRIOR, True),
    "pgdown": (VK_NEXT, True),
    "pagedown": (VK_NEXT, True),
    "left": (VK_LEFT, True),
    "up": (VK_UP, True),
    "right": (VK_RIGHT, True),
    "down": (VK_DOWN, True),
}

# punctuation -> virtual key code on a US layout; other layouts place these
# differently, so only the common ones are covered
PUNCTUATION_KEYS: dict[str, int] = {
    ";": 0xBA,
    "=": 0xBB,
    ",": 0xBC,
    "-": 0xBD,
    ".": 0xBE,
    "/": 0xBF,
    "`": 0xC0,
    "[": 0xDB,
    "\\": 0xDC,
    "]": 0xDD,
    "'": 0xDE,
    # the shifted twins, which is how a key sequence spells them
    ":": 0xBA,
    "+": 0xBB,
    "<": 0xBC,
    "_": 0xBD,
    ">": 0xBE,
    "?": 0xBF,
    "~": 0xC0,
    "{": 0xDB,
    "|": 0xDC,
    "}": 0xDD,
    '"': 0xDE,
    "!": 0x31,
    "@": 0x32,
    "#": 0x33,
    "$": 0x34,
    "%": 0x35,
    "^": 0x36,
    "&": 0x37,
    "*": 0x38,
    "(": 0x39,
    ")": 0x30,
}


@dataclass(frozen=True)
class Shortcut:
    """A key sequence, as the Windows hooks need to see it."""

    # the virtual key of the key or mouse button
    code: int
    modifiers: frozenset[Modifier]
    # the extended-key flag the event must carry, for the keys the number pad
    # shares a virtual key with the main keyboard; None when nothing else uses
    # the key, so the flag does not matter
    extended: bool | None = None

    @property
    def is_mouse(self) -> bool:
        return self.code in MOUSE_CODES


def parse_shortcut(text: str) -> Shortcut | None:
    """Turn portable key sequence text like "Ctrl+Alt+1" or "Caps+Mouse4"
    into virtual keys."""
    text = text.strip()
    if not text:
        return None
    # a trailing "+" is the key, not a separator
    if text.endswith("+"):
        parts = [part for part in text[:-1].split("+") if part] + ["+"]
        if len(parts) >= 2 and parts[-2].strip().lower() == "num":
            # "Num+" is the number pad's plus, not a part called "Num"
            parts[-2:] = ["Num+"]
    else:
        parts = [part for part in text.split("+") if part]
    if not parts:
        return None

    modifiers: set[Modifier] = set()
    for part in parts[:-1]:
        modifier = MODIFIER_NAMES.get(part.strip().lower())
        if modifier is None:
            # an unrecognised piece would silently widen the shortcut
            return None
        modifiers.add(modifier)

    key = _lookup_key(parts[-1].strip())
    if key is None:
        return None
    code, extended = key
    if not modifiers and code in BUTTONS_NEEDING_MODIFIER:
        return None
    return Shortcut(code=code, modifiers=frozenset(modifiers), extended=extended)


def _lookup_key(name: str) -> tuple[int, bool | None] | None:
    """The virtual key a key sequence's last part names, with the extended-key
    flag the event must carry, or None when the name is not a key we can see."""
    if not name:
        return None
    lowered = name.lower().replace(" ", "")
    if lowered.startswith("num") and (key := _numpad_key(lowered[3:])):
        return key
    if shared := SHARED_KEYS.get(lowered):
        return shared
    if code := NAMED_KEYS.get(lowered):
        return (code, None)
    if code := MOUSE_BUTTONS.get(lowered):
        return (code, None)
    if lowered.startswith("f") and lowered[1:].isdigit():
        number = int(lowered[1:])
        if 1 <= number <= 24:
            return (0x70 + number - 1, None)
    if len(name) == 1:
        char = name.upper()
        if char.isdigit():
            # the number row only; the pad's digits are "Num0" to "Num9"
            return (ord(char), None)
        if "A" <= char <= "Z":
            return (ord(char), None)
        if code := PUNCTUATION_KEYS.get(char):
            return (code, None)
    return None


def _numpad_key(name: str) -> tuple[int, bool | None] | None:
    """The same, for what follows the "Num" of a number pad key."""
    if len(name) == 1 and name.isdigit():
        return (VK_NUMPAD0 + int(name), None)
    if code := NUMPAD_KEYS.get(name):
        return (code, None)
    if shared := SHARED_KEYS.get(name):
        # the twin of a key on the main keyboard, so it is the extended-key
        # flag that separates them
        code, extended = shared
        return (code, not extended)
    return None


def numpad_name(name: str) -> str:
    """The number pad's spelling of a key, where the pad has that key."""
    prefixed = f"Num{name}"
    return prefixed if _lookup_key(prefixed) else name


def shortcut_has_modifier(text: str) -> bool:
    shortcut = parse_shortcut(text)
    return bool(shortcut and shortcut.modifiers)


def _mouse_button(message: int, mouse_data: int) -> tuple[int, bool] | None:
    """The virtual key and press state of a low-level mouse message."""
    if button := MOUSE_MESSAGES.get(message):
        return button
    if message in (WM_XBUTTONDOWN, WM_XBUTTONUP):
        which = (mouse_data >> 16) & 0xFFFF
        code = {XBUTTON1: VK_XBUTTON1, XBUTTON2: VK_XBUTTON2}.get(which)
        if code is not None:
            return (code, message == WM_XBUTTONDOWN)
    return None


# System-wide keys
######################################################################


class GlobalReviewHotkeys(QObject):
    """Installs the system-wide shortcuts and forwards them to the reviewer."""

    triggered = pyqtSignal(str)

    def __init__(self, mw: aqt.main.AnkiQt) -> None:
        # no Qt parent: the main window keeps the only reference
        super().__init__()
        self.mw = mw
        # opaque HHOOKs, and the ctypes trampolines Windows calls
        self._hook: Any = None
        self._hook_proc: Any = None
        self._mouse_hook: Any = None
        self._mouse_hook_proc: Any = None
        self._user32: Any = None
        # virtual key code -> candidate bindings, most specific first
        self._bindings: dict[int, list[tuple[Shortcut, Action]]] = {}
        # the (virtual key, extended-key flag) pairs whose press we swallowed
        self._swallowed: set[tuple[int, bool | None]] = set()
        # Caps Lock as a modifier: whether a shortcut uses it, whether it is
        # held, whether its press was swallowed, and whether anything else was
        # pressed while it was held (so the release should not toggle it)
        self._caps_is_modifier = False
        self._caps_held = False
        self._caps_swallowed = False
        self._caps_used = False
        # Queued so the work happens after the keyboard hook has returned;
        # a slow hook makes Windows drop it.
        # PyQt accepts the connection type at runtime; its stubs do not
        self.triggered.connect(  # type: ignore[call-arg]
            self._on_triggered, Qt.ConnectionType.QueuedConnection
        )

    # Setup / teardown
    ######################################################################

    def reload(self) -> None:
        """Match the hook to the settings, installing or removing it."""
        settings = load_settings(self.mw.pm)
        # start over, as the bindings may now need a different set of hooks
        self.remove()
        self._bindings = self._build_bindings(settings)
        self._caps_is_modifier = any(
            "caps" in shortcut.modifiers
            for candidates in self._bindings.values()
            for shortcut, _action in candidates
        )
        if not settings.enabled or not self._bindings:
            return
        self.install()

    def _needs_mouse_hook(self) -> bool:
        return any(code in MOUSE_CODES for code in self._bindings)

    def _build_bindings(
        self, settings: PinToTopSettings
    ) -> dict[int, list[tuple[Shortcut, Action]]]:
        bindings: dict[int, list[tuple[Shortcut, Action]]] = {}
        for action in ACTIONS:
            shortcut = parse_shortcut(settings.keys.get(action, ""))
            if shortcut is None:
                continue
            bindings.setdefault(shortcut.code, []).append((shortcut, action))
        for candidates in bindings.values():
            # so that Ctrl+Alt+R wins over a plain R on the same key
            candidates.sort(key=lambda pair: len(pair[0].modifiers), reverse=True)
        return bindings

    def install(self) -> None:
        if self._hook is not None:
            return
        if os.environ.get("ANKI_DISABLE_GLOBAL_ANSWER_KEYS"):
            return
        if sys.platform != "win32":
            # No supported backend yet; in-app shortcuts keep working.
            return
        try:
            self._install_windows_hook()
        except Exception as exc:
            print(f"system-wide review keys unavailable: {exc}")
            return
        if self._needs_mouse_hook():
            try:
                self._install_windows_mouse_hook()
            except Exception as exc:
                print(f"system-wide review mouse buttons unavailable: {exc}")

    def remove(self) -> None:
        for hook in (self._hook, self._mouse_hook):
            if hook is None or sys.platform != "win32":
                continue
            try:
                import ctypes

                ctypes.windll.user32.UnhookWindowsHookEx(hook)
            except Exception:
                pass
        self._hook = None
        self._hook_proc = None
        self._mouse_hook = None
        self._mouse_hook_proc = None
        self._swallowed.clear()
        self._caps_held = False
        self._caps_swallowed = False
        self._caps_used = False

    def _install_windows_hook(self) -> None:
        if sys.platform != "win32":
            # also tells the type checker the rest is Windows-only
            return
        import ctypes
        from ctypes import wintypes

        class KBDLLHOOKSTRUCT(ctypes.Structure):
            _fields_ = [
                ("vkCode", wintypes.DWORD),
                ("scanCode", wintypes.DWORD),
                ("flags", wintypes.DWORD),
                ("time", wintypes.DWORD),
                ("dwExtraInfo", ctypes.c_size_t),
            ]

        hook_proc_type = ctypes.WINFUNCTYPE(
            ctypes.c_ssize_t, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM
        )
        user32 = ctypes.windll.user32
        user32.SetWindowsHookExW.restype = wintypes.HANDLE
        user32.SetWindowsHookExW.argtypes = [
            ctypes.c_int,
            hook_proc_type,
            wintypes.HINSTANCE,
            wintypes.DWORD,
        ]
        user32.CallNextHookEx.restype = ctypes.c_ssize_t
        user32.CallNextHookEx.argtypes = [
            wintypes.HANDLE,
            ctypes.c_int,
            wintypes.WPARAM,
            wintypes.LPARAM,
        ]
        user32.GetAsyncKeyState.restype = ctypes.c_short
        user32.GetAsyncKeyState.argtypes = [ctypes.c_int]
        user32.keybd_event.restype = None
        user32.keybd_event.argtypes = [
            wintypes.BYTE,
            wintypes.BYTE,
            wintypes.DWORD,
            ctypes.c_size_t,
        ]
        self._user32 = user32

        def callback(n_code: int, w_param: int, l_param: int) -> int:
            swallow = False
            try:
                if n_code == HC_ACTION:
                    event = ctypes.cast(
                        l_param, ctypes.POINTER(KBDLLHOOKSTRUCT)
                    ).contents
                    if event.dwExtraInfo != INJECTED_MARKER:
                        swallow = self._handle_key(
                            event.vkCode,
                            w_param in (WM_KEYDOWN, WM_SYSKEYDOWN),
                            bool(event.flags & LLKHF_EXTENDED),
                        )
            except Exception:
                swallow = False
            if swallow:
                return 1
            return user32.CallNextHookEx(self._hook, n_code, w_param, l_param)

        # Keep a reference, or the trampoline is garbage collected.
        self._hook_proc = hook_proc_type(callback)
        hook = user32.SetWindowsHookExW(
            WH_KEYBOARD_LL, self._hook_proc, wintypes.HINSTANCE(0), 0
        )
        if not hook:
            self._hook_proc = None
            raise OSError(f"SetWindowsHookExW failed: {ctypes.GetLastError()}")
        self._hook = hook

    def _install_windows_mouse_hook(self) -> None:
        if sys.platform != "win32":
            return
        import ctypes
        from ctypes import wintypes

        class MSLLHOOKSTRUCT(ctypes.Structure):
            _fields_ = [
                ("pt", wintypes.POINT),
                ("mouseData", wintypes.DWORD),
                ("flags", wintypes.DWORD),
                ("time", wintypes.DWORD),
                ("dwExtraInfo", ctypes.c_size_t),
            ]

        hook_proc_type = ctypes.WINFUNCTYPE(
            ctypes.c_ssize_t, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM
        )
        # argument types were set up by _install_windows_hook()
        user32 = ctypes.windll.user32

        def callback(n_code: int, w_param: int, l_param: int) -> int:
            swallow = False
            try:
                # every mouse move comes through here, so bail out early
                if n_code == HC_ACTION and (
                    w_param in MOUSE_MESSAGES
                    or w_param in (WM_XBUTTONDOWN, WM_XBUTTONUP)
                ):
                    event = ctypes.cast(
                        l_param, ctypes.POINTER(MSLLHOOKSTRUCT)
                    ).contents
                    if button := _mouse_button(w_param, event.mouseData):
                        swallow = self._handle_key(*button)
            except Exception:
                swallow = False
            if swallow:
                return 1
            return user32.CallNextHookEx(self._mouse_hook, n_code, w_param, l_param)

        self._mouse_hook_proc = hook_proc_type(callback)
        hook = user32.SetWindowsHookExW(
            WH_MOUSE_LL, self._mouse_hook_proc, wintypes.HINSTANCE(0), 0
        )
        if not hook:
            self._mouse_hook_proc = None
            raise OSError(f"SetWindowsHookExW failed: {ctypes.GetLastError()}")
        self._mouse_hook = hook

    # Key handling
    ######################################################################

    def _handle_key(
        self, vk_code: int, is_down: bool, extended: bool | None = None
    ) -> bool:
        """Return True to keep the event from reaching other applications.

        extended is the event's extended-key flag, which is what separates the
        number pad's Enter and navigation keys from the main keyboard's; None
        when there is none to read. Mouse buttons come through here too, as
        their virtual keys."""
        if vk_code == VK_CAPITAL and self._caps_is_modifier:
            return self._handle_caps(is_down)

        if not is_down:
            if (vk_code, extended) in self._swallowed:
                # the press was ours, so the release is too; a release on its
                # own confuses applications that tracked neither
                self._swallowed.discard((vk_code, extended))
                return True
            return False

        if self._caps_held:
            # a combination, so letting go of Caps Lock should not toggle it
            self._caps_used = True

        candidates = self._bindings.get(vk_code)
        if not candidates:
            return False
        if self.mw.state != "review":
            # nothing to grade, so leave the key to whatever is in front
            return False

        for shortcut, action in candidates:
            if (
                shortcut.extended is not None
                and extended is not None
                and shortcut.extended != extended
            ):
                # the twin of this key on the other half of the keyboard
                continue
            if self._modifiers_held(shortcut.modifiers):
                self._swallowed.add((vk_code, extended))
                self.triggered.emit(action)
                return True
        return False

    def _handle_caps(self, is_down: bool) -> bool:
        if is_down:
            if not self._caps_held:
                self._caps_held = True
                self._caps_used = False
                # Only take Caps Lock over while there is a card to grade;
                # otherwise it toggles as usual.
                self._caps_swallowed = self.mw.state == "review"
            # key repeats follow the first press
            return self._caps_swallowed

        self._caps_held = False
        if not self._caps_swallowed:
            return False
        self._caps_swallowed = False
        if not self._caps_used:
            # tapped on its own, so give back the toggle it would have made
            self._tap_caps_lock()
        return True

    def _tap_caps_lock(self) -> None:
        try:
            self._user32.keybd_event(VK_CAPITAL, 0, 0, INJECTED_MARKER)
            self._user32.keybd_event(VK_CAPITAL, 0, KEYEVENTF_KEYUP, INJECTED_MARKER)
        except Exception:
            pass

    def _modifiers_held(self, required: frozenset[Modifier]) -> bool:
        """True when exactly the wanted modifiers are down, and nothing else."""
        for modifier, codes in MODIFIER_KEYS.items():
            held = any(self._user32.GetAsyncKeyState(code) & 0x8000 for code in codes)
            if held != (modifier in required):
                return False
        if self._caps_is_modifier and self._caps_held != ("caps" in required):
            return False
        return True

    # Forwarding
    ######################################################################

    def _on_triggered(self, action: str) -> None:
        if self.mw.state != "review":
            return
        reviewer = getattr(self.mw, "reviewer", None)
        if reviewer is None:
            return
        if action == "show_answer":
            reviewer.flip_card_from_global_shortcut()
        elif action == "replay":
            reviewer.replay_audio_from_global_shortcut()
        elif ease := ACTION_EASES.get(action):
            reviewer.answer_card_from_global_shortcut(ease)


# Settings dialog
######################################################################


def action_label(action: Action) -> str:
    if action == "again":
        return tr.studying_again()
    if action == "good":
        return tr.studying_good()
    if action == "show_answer":
        return tr.studying_show_answer()
    return tr.actions_replay_audio()


QT_MODIFIER_KEYS = frozenset(
    (
        Qt.Key.Key_Control,
        Qt.Key.Key_Shift,
        Qt.Key.Key_Alt,
        Qt.Key.Key_AltGr,
        Qt.Key.Key_Meta,
        Qt.Key.Key_Super_L,
        Qt.Key.Key_Super_R,
    )
)

QT_MOUSE_BUTTONS: dict[Qt.MouseButton, str] = {
    Qt.MouseButton.LeftButton: "LeftClick",
    Qt.MouseButton.RightButton: "RightClick",
    Qt.MouseButton.MiddleButton: "MiddleClick",
    Qt.MouseButton.BackButton: "Mouse4",
    Qt.MouseButton.ForwardButton: "Mouse5",
}


def shortcut_text(
    modifiers: Qt.KeyboardModifier, caps: bool, key_name: str | None
) -> str:
    """Build shortcut text like "Caps+Ctrl+1" from what is held."""
    parts = []
    if caps:
        parts.append("Caps")
    if modifiers & Qt.KeyboardModifier.ControlModifier:
        parts.append("Ctrl")
    if modifiers & Qt.KeyboardModifier.AltModifier:
        parts.append("Alt")
    if modifiers & Qt.KeyboardModifier.ShiftModifier:
        parts.append("Shift")
    if modifiers & Qt.KeyboardModifier.MetaModifier:
        parts.append("Win" if sys.platform == "win32" else "Meta")
    if key_name:
        parts.append(key_name)
    return "+".join(parts)


class ShortcutEdit(QLineEdit):
    """Records a key or mouse button, with Caps Lock allowed as a modifier.

    QKeySequenceEdit knows neither, so this takes the input itself. Click to
    focus, then press the shortcut; Backspace or Delete on its own clears it.
    """

    shortcut_changed = pyqtSignal(str)

    def __init__(self, text: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setReadOnly(True)
        self.setPlaceholderText(tr.qt_misc_pin_to_top_key_placeholder())
        # right click is a shortcut here, not a menu
        self.setContextMenuPolicy(Qt.ContextMenuPolicy.NoContextMenu)
        self._shortcut = ""
        self._caps_held = False
        self.set_shortcut(text)

    def shortcut(self) -> str:
        return self._shortcut

    def set_shortcut(self, text: str) -> None:
        self._shortcut = text
        self.setText(text)
        self.shortcut_changed.emit(text)

    def _show_held(self, modifiers: Qt.KeyboardModifier) -> None:
        held = shortcut_text(modifiers, self._caps_held, None)
        self.setText(f"{held}+..." if held else self._shortcut)

    def keyPressEvent(self, evt: QKeyEvent | None) -> None:
        assert evt is not None
        key = evt.key()
        # the number pad is recorded as its own set of keys, so its modifier
        # is read here rather than kept as part of the shortcut
        keypad = bool(evt.modifiers() & Qt.KeyboardModifier.KeypadModifier)
        modifiers = evt.modifiers() & ~Qt.KeyboardModifier.KeypadModifier
        if key == Qt.Key.Key_CapsLock:
            self._caps_held = True
            self._show_held(modifiers)
            return
        if key in QT_MODIFIER_KEYS:
            self._show_held(modifiers)
            return
        if evt.isAutoRepeat() or key in (0, Qt.Key.Key_unknown):
            return
        if (
            key in (Qt.Key.Key_Backspace, Qt.Key.Key_Delete)
            and not modifiers
            and not self._caps_held
            and not keypad
        ):
            self.set_shortcut("")
            return
        name = QKeySequence(key).toString(QKeySequence.SequenceFormat.PortableText)
        if keypad:
            name = numpad_name(name)
        text = shortcut_text(modifiers, self._caps_held, name)
        if parse_shortcut(text) is None:
            # a key the hooks can't see; keep what was there
            self.setText(self._shortcut)
            return
        self.set_shortcut(text)

    def keyReleaseEvent(self, evt: QKeyEvent | None) -> None:
        assert evt is not None
        if evt.key() == Qt.Key.Key_CapsLock and not evt.isAutoRepeat():
            self._caps_held = False
        self._show_held(evt.modifiers() & ~Qt.KeyboardModifier.KeypadModifier)

    def mousePressEvent(self, evt: QMouseEvent | None) -> None:
        assert evt is not None
        if not self.hasFocus():
            # the first click picks the box
            self.setFocus(Qt.FocusReason.MouseFocusReason)
            evt.accept()
            return
        name = QT_MOUSE_BUTTONS.get(evt.button())
        if name is None:
            return
        modifiers = evt.modifiers() & ~Qt.KeyboardModifier.KeypadModifier
        text = shortcut_text(modifiers, self._caps_held, name)
        if parse_shortcut(text) is None:
            # a plain left or right click
            return
        evt.accept()
        self.set_shortcut(text)

    def mouseDoubleClickEvent(self, evt: QMouseEvent | None) -> None:
        # the second press of a double click, recorded the same way
        self.mousePressEvent(evt)

    def focusOutEvent(self, evt: QFocusEvent | None) -> None:
        self._caps_held = False
        self.setText(self._shortcut)
        super().focusOutEvent(evt)


def _caps_lock_on() -> bool | None:
    """Whether Caps Lock is toggled on, where that can be read."""
    if sys.platform != "win32":
        return None
    try:
        import ctypes

        return bool(ctypes.windll.user32.GetKeyState(VK_CAPITAL) & 1)
    except Exception:
        return None


def _set_caps_lock(on: bool) -> None:
    if sys.platform != "win32" or _caps_lock_on() in (None, on):
        return
    try:
        import ctypes

        user32 = ctypes.windll.user32
        user32.keybd_event(VK_CAPITAL, 0, 0, INJECTED_MARKER)
        user32.keybd_event(VK_CAPITAL, 0, KEYEVENTF_KEYUP, INJECTED_MARKER)
    except Exception:
        pass


class PinToTopDialog(QDialog):
    def __init__(self, mw: aqt.main.AnkiQt) -> None:
        super().__init__(mw)
        self.mw = mw
        self.setWindowTitle(tr.qt_misc_pin_to_top_title())
        disable_help_button(self)
        self.setWindowModality(Qt.WindowModality.ApplicationModal)

        self.settings = load_settings(mw.pm)
        # Holding Caps Lock to record a shortcut toggles it; put it back how
        # it was when the dialog closes.
        self._caps_lock_was_on = _caps_lock_on()
        # The hooks would take the keys being recorded, so pause them while
        # the dialog is open.
        if hotkeys := getattr(mw, "pin_to_top_hotkeys", None):
            hotkeys.remove()

        layout = QVBoxLayout(self)
        self.enabled = QCheckBox(tr.qt_misc_pin_to_top_enable(), self)
        self.enabled.setChecked(self.settings.enabled)
        layout.addWidget(self.enabled)

        help_label = QLabel(tr.qt_misc_pin_to_top_enable_help())
        help_label.setWordWrap(True)
        help_label.setEnabled(False)
        layout.addWidget(help_label)

        self.keys_group = QGroupBox(tr.qt_misc_pin_to_top_keys(), self)
        form = QFormLayout(self.keys_group)
        keys_help = QLabel(tr.qt_misc_pin_to_top_keys_help())
        keys_help.setWordWrap(True)
        keys_help.setEnabled(False)
        form.addRow(keys_help)
        self.key_edits: dict[Action, ShortcutEdit] = {}
        for action in ACTIONS:
            edit = ShortcutEdit(
                self.settings.keys.get(action, DEFAULT_KEYS[action]), self.keys_group
            )
            qconnect(edit.shortcut_changed, self._on_keys_changed)
            form.addRow(action_label(action), edit)
            self.key_edits[action] = edit
        layout.addWidget(self.keys_group)

        self.warning = QLabel(tr.qt_misc_pin_to_top_no_modifier())
        self.warning.setWordWrap(True)
        layout.addWidget(self.warning)

        if not keys_are_supported():
            unsupported = QLabel(tr.qt_misc_pin_to_top_keys_unsupported())
            unsupported.setWordWrap(True)
            unsupported.setEnabled(False)
            layout.addWidget(unsupported)

        buttons = QDialogButtonBox(
            QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Cancel
        )
        qconnect(buttons.accepted, self.accept)
        qconnect(buttons.rejected, self.reject)
        layout.addWidget(buttons)

        qconnect(self.enabled.toggled, self._on_enabled_toggled)
        self._on_enabled_toggled(self.enabled.isChecked())

        self.setMinimumWidth(420)
        self.show()

    def _on_enabled_toggled(self, on: bool) -> None:
        self.keys_group.setEnabled(on)
        self._on_keys_changed()

    def _on_keys_changed(self, *_args: Any) -> None:
        unmodified = [
            text
            for text in self.keys_from_dialog().values()
            if text and not shortcut_has_modifier(text)
        ]
        self.warning.setVisible(bool(unmodified) and self.enabled.isChecked())

    def keys_from_dialog(self) -> dict[Action, str]:
        return {action: edit.shortcut() for action, edit in self.key_edits.items()}

    def settings_from_dialog(self) -> PinToTopSettings:
        return PinToTopSettings(
            enabled=self.enabled.isChecked(), keys=self.keys_from_dialog()
        )

    def accept(self) -> None:
        self.mw.apply_pin_to_top_settings(self.settings_from_dialog())
        super().accept()

    def done(self, result: int) -> None:
        if self._caps_lock_was_on is not None:
            _set_caps_lock(self._caps_lock_was_on)
        # accept() has already reloaded them with the new settings; this
        # covers a cancel
        if hotkeys := getattr(self.mw, "pin_to_top_hotkeys", None):
            hotkeys.reload()
        super().done(result)


def keys_are_supported() -> bool:
    return sys.platform == "win32"


def open_pin_to_top_dialog(mw: aqt.main.AnkiQt) -> PinToTopDialog:
    return PinToTopDialog(mw)
