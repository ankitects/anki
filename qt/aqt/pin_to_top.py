# Copyright: Ankitects Pty Ltd and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

"""Keep Anki's window on top, and grade cards while another app has focus.

The feature is off by default. When it is enabled, the main window is kept
above other windows and a low-level Windows keyboard hook watches for the
four shortcuts configured here, so the card Anki is showing can be graded,
flipped or replayed without leaving whatever else is in front. The hook only
swallows a shortcut while the reviewer is up; at any other time the key is
passed on untouched.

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

Action = Literal["again", "easy", "show_answer", "replay"]

ACTIONS: tuple[Action, ...] = ("again", "easy", "show_answer", "replay")

# ease passed to the reviewer for the two grading actions
ACTION_EASES: dict[str, Literal[1, 2, 3, 4]] = {"again": 1, "easy": 4}

DEFAULT_KEYS: dict[Action, str] = {
    "again": "Ctrl+Alt+1",
    "easy": "Ctrl+Alt+4",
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
HC_ACTION = 0
WM_KEYDOWN = 0x0100
WM_SYSKEYDOWN = 0x0104

VK_SHIFT = 0x10
VK_CONTROL = 0x11
VK_MENU = 0x12
VK_LWIN = 0x5B
VK_RWIN = 0x5C

Modifier = Literal["ctrl", "alt", "shift", "meta"]

# The virtual keys each modifier is read from. Windows reports the left and
# right pair through these, so one check covers both sides.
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
}

# key sequence name -> virtual key code, for the keys that are not a plain
# letter, digit or piece of punctuation
NAMED_KEYS: dict[str, int] = {
    "space": 0x20,
    "tab": 0x09,
    "backtab": 0x09,
    "backspace": 0x08,
    "return": 0x0D,
    "enter": 0x0D,
    "esc": 0x1B,
    "escape": 0x1B,
    "ins": 0x2D,
    "insert": 0x2D,
    "del": 0x2E,
    "delete": 0x2E,
    "home": 0x24,
    "end": 0x23,
    "pgup": 0x21,
    "pageup": 0x21,
    "pgdown": 0x22,
    "pagedown": 0x22,
    "left": 0x25,
    "up": 0x26,
    "right": 0x27,
    "down": 0x28,
    "numlock": 0x90,
    "scrolllock": 0x91,
    "pause": 0x13,
    "print": 0x2C,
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
    """A key sequence, as the Windows keyboard hook needs to see it."""

    # the key itself; a digit also matches its numpad twin
    codes: tuple[int, ...]
    modifiers: frozenset[Modifier]


def parse_shortcut(text: str) -> Shortcut | None:
    """Turn portable key sequence text like "Ctrl+Alt+1" into virtual keys."""
    text = text.strip()
    if not text:
        return None
    # a trailing "+" is the key, not a separator
    if text.endswith("+"):
        parts = [part for part in text[:-1].split("+") if part] + ["+"]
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

    codes = _key_codes(parts[-1].strip())
    if not codes:
        return None
    return Shortcut(codes=codes, modifiers=frozenset(modifiers))


def _key_codes(name: str) -> tuple[int, ...]:
    if not name:
        return ()
    lowered = name.lower()
    if code := NAMED_KEYS.get(lowered):
        return (code,)
    if lowered.startswith("f") and lowered[1:].isdigit():
        number = int(lowered[1:])
        if 1 <= number <= 24:
            return (0x70 + number - 1,)
    if len(name) == 1:
        char = name.upper()
        if char.isdigit():
            # the main row and the numpad; both read as the same key here
            return (ord(char), 0x60 + int(char))
        if "A" <= char <= "Z":
            return (ord(char),)
        if code := PUNCTUATION_KEYS.get(char):
            return (code,)
    return ()


def shortcut_has_modifier(text: str) -> bool:
    shortcut = parse_shortcut(text)
    return bool(shortcut and shortcut.modifiers)


# System-wide keys
######################################################################


class GlobalReviewHotkeys(QObject):
    """Installs the system-wide shortcuts and forwards them to the reviewer."""

    triggered = pyqtSignal(str)

    def __init__(self, mw: aqt.main.AnkiQt) -> None:
        # no Qt parent: the main window keeps the only reference
        super().__init__()
        self.mw = mw
        # an opaque HHOOK, and the ctypes trampoline Windows calls
        self._hook: Any = None
        self._hook_proc: Any = None
        self._user32: Any = None
        # virtual key code -> candidate bindings, most specific first
        self._bindings: dict[int, list[tuple[Shortcut, Action]]] = {}
        self._swallowed: set[int] = set()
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
        self._bindings = self._build_bindings(settings)
        if not settings.enabled or not self._bindings:
            self.remove()
            return
        self.install()

    def _build_bindings(
        self, settings: PinToTopSettings
    ) -> dict[int, list[tuple[Shortcut, Action]]]:
        bindings: dict[int, list[tuple[Shortcut, Action]]] = {}
        for action in ACTIONS:
            shortcut = parse_shortcut(settings.keys.get(action, ""))
            if shortcut is None:
                continue
            for code in shortcut.codes:
                bindings.setdefault(code, []).append((shortcut, action))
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

    def remove(self) -> None:
        if self._hook is None:
            return
        try:
            import ctypes

            ctypes.windll.user32.UnhookWindowsHookEx(self._hook)
        except Exception:
            pass
        self._hook = None
        self._hook_proc = None
        self._swallowed.clear()

    def _install_windows_hook(self) -> None:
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
        self._user32 = user32

        def callback(n_code: int, w_param: int, l_param: int) -> int:
            swallow = False
            try:
                if n_code == HC_ACTION:
                    event = ctypes.cast(
                        l_param, ctypes.POINTER(KBDLLHOOKSTRUCT)
                    ).contents
                    swallow = self._handle_key(
                        event.vkCode, w_param in (WM_KEYDOWN, WM_SYSKEYDOWN)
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

    # Key handling
    ######################################################################

    def _handle_key(self, vk_code: int, is_down: bool) -> bool:
        """Return True to keep the event from reaching other applications."""
        if not is_down:
            if vk_code in self._swallowed:
                # the press was ours, so the release is too; a release on its
                # own confuses applications that tracked neither
                self._swallowed.discard(vk_code)
                return True
            return False

        candidates = self._bindings.get(vk_code)
        if not candidates:
            return False
        if self.mw.state != "review":
            # nothing to grade, so leave the key to whatever is in front
            return False

        for shortcut, action in candidates:
            if self._modifiers_held(shortcut.modifiers):
                self._swallowed.add(vk_code)
                self.triggered.emit(action)
                return True
        return False

    def _modifiers_held(self, required: frozenset[Modifier]) -> bool:
        """True when exactly the wanted modifiers are down, and nothing else."""
        for modifier, codes in MODIFIER_KEYS.items():
            held = any(self._user32.GetAsyncKeyState(code) & 0x8000 for code in codes)
            if held != (modifier in required):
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
    if action == "easy":
        return tr.studying_easy()
    if action == "show_answer":
        return tr.studying_show_answer()
    return tr.actions_replay_audio()


class PinToTopDialog(QDialog):
    def __init__(self, mw: aqt.main.AnkiQt) -> None:
        super().__init__(mw)
        self.mw = mw
        self.setWindowTitle(tr.qt_misc_pin_to_top_title())
        disable_help_button(self)
        self.setWindowModality(Qt.WindowModality.ApplicationModal)

        self.settings = load_settings(mw.pm)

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
        self.key_edits: dict[Action, QKeySequenceEdit] = {}
        for action in ACTIONS:
            edit = QKeySequenceEdit(self.keys_group)
            edit.setKeySequence(
                QKeySequence(
                    self.settings.keys.get(action, DEFAULT_KEYS[action]),
                    QKeySequence.SequenceFormat.PortableText,
                )
            )
            # a single combination, not a chord
            if setter := getattr(edit, "setMaximumSequenceLength", None):
                setter(1)
            qconnect(edit.keySequenceChanged, self._on_keys_changed)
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
        return {
            action: edit.keySequence().toString(
                QKeySequence.SequenceFormat.PortableText
            )
            for action, edit in self.key_edits.items()
        }

    def settings_from_dialog(self) -> PinToTopSettings:
        return PinToTopSettings(
            enabled=self.enabled.isChecked(), keys=self.keys_from_dialog()
        )

    def accept(self) -> None:
        self.mw.apply_pin_to_top_settings(self.settings_from_dialog())
        super().accept()


def keys_are_supported() -> bool:
    return sys.platform == "win32"


def open_pin_to_top_dialog(mw: aqt.main.AnkiQt) -> PinToTopDialog:
    return PinToTopDialog(mw)
