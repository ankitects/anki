# Copyright: Ankitects Pty Ltd and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

from aqt.pin_to_top import (
    VK_CAPITAL,
    VK_CONTROL,
    VK_LBUTTON,
    VK_MBUTTON,
    VK_XBUTTON1,
    VK_XBUTTON2,
    WM_LBUTTONDOWN,
    WM_XBUTTONDOWN,
    WM_XBUTTONUP,
    GlobalReviewHotkeys,
    PinToTopSettings,
    _mouse_button,
    parse_shortcut,
    shortcut_has_modifier,
)


def test_parse_keyboard_shortcuts() -> None:
    shortcut = parse_shortcut("Ctrl+Alt+1")
    assert shortcut is not None
    assert shortcut.modifiers == {"ctrl", "alt"}
    assert shortcut.codes == (0x31, 0x61)
    assert not shortcut.is_mouse
    assert parse_shortcut("Ctrl+Bogus+1") is None
    assert parse_shortcut("") is None


def test_parse_caps_modifier() -> None:
    shortcut = parse_shortcut("Caps+1")
    assert shortcut is not None
    assert shortcut.modifiers == {"caps"}
    assert shortcut_has_modifier("Caps+1")
    alias = parse_shortcut("CapsLock+Shift+R")
    assert alias is not None
    assert alias.modifiers == {"caps", "shift"}


def test_parse_mouse_buttons() -> None:
    back = parse_shortcut("Mouse4")
    assert back is not None
    assert back.codes == (VK_XBUTTON1,)
    assert back.is_mouse
    assert not shortcut_has_modifier("Mouse4")
    middle = parse_shortcut("Caps+MiddleClick")
    assert middle is not None
    assert middle.codes == (VK_MBUTTON,)
    assert middle.modifiers == {"caps"}
    # a bare left or right click would take over the mouse
    assert parse_shortcut("LeftClick") is None
    assert parse_shortcut("RightClick") is None
    left = parse_shortcut("Ctrl+LeftClick")
    assert left is not None
    assert left.codes == (VK_LBUTTON,)


def test_mouse_messages() -> None:
    assert _mouse_button(WM_LBUTTONDOWN, 0) == (VK_LBUTTON, True)
    assert _mouse_button(WM_XBUTTONDOWN, 1 << 16) == (VK_XBUTTON1, True)
    assert _mouse_button(WM_XBUTTONUP, 2 << 16) == (VK_XBUTTON2, False)
    assert _mouse_button(0x0200, 0) is None  # mouse move


class FakeUser32:
    def __init__(self) -> None:
        self.held: set[int] = set()
        self.taps = 0

    def GetAsyncKeyState(self, code: int) -> int:
        return 0x8000 if code in self.held else 0

    def keybd_event(self, vk: int, scan: int, flags: int, extra: int) -> None:
        if vk == VK_CAPITAL and not flags:
            self.taps += 1


def _hotkeys(keys: dict[str, str]) -> tuple[Any, FakeUser32, list[str]]:
    hotkeys: Any = GlobalReviewHotkeys.__new__(GlobalReviewHotkeys)
    settings = PinToTopSettings.from_json({"enabled": True, "keys": keys})
    hotkeys.mw = SimpleNamespace(state="review")
    hotkeys._bindings = hotkeys._build_bindings(settings)
    hotkeys._swallowed = set()
    hotkeys._caps_is_modifier = True
    hotkeys._caps_held = False
    hotkeys._caps_swallowed = False
    hotkeys._caps_used = False
    user32 = FakeUser32()
    hotkeys._user32 = user32
    fired: list[str] = []
    hotkeys.triggered = SimpleNamespace(emit=fired.append)
    return hotkeys, user32, fired


def test_caps_combination_is_swallowed_without_toggling() -> None:
    hotkeys, user32, fired = _hotkeys({"again": "Caps+1"})
    assert hotkeys._handle_key(VK_CAPITAL, True)
    assert hotkeys._handle_key(0x31, True)
    assert hotkeys._handle_key(0x31, False)
    assert hotkeys._handle_key(VK_CAPITAL, False)
    assert fired == ["again"]
    assert user32.taps == 0


def test_caps_tap_on_its_own_still_toggles() -> None:
    hotkeys, user32, fired = _hotkeys({"again": "Caps+1"})
    assert hotkeys._handle_key(VK_CAPITAL, True)
    assert hotkeys._handle_key(VK_CAPITAL, False)
    assert fired == []
    assert user32.taps == 1


def test_caps_left_alone_outside_review() -> None:
    hotkeys, user32, fired = _hotkeys({"again": "Caps+1"})
    hotkeys.mw.state = "deckBrowser"
    assert not hotkeys._handle_key(VK_CAPITAL, True)
    assert not hotkeys._handle_key(VK_CAPITAL, False)
    assert user32.taps == 0


def test_key_without_caps_does_not_match_caps_binding() -> None:
    hotkeys, _user32, fired = _hotkeys({"again": "Caps+1", "easy": "Ctrl+1"})
    assert not hotkeys._handle_key(0x31, True)
    hotkeys._user32.held.add(VK_CONTROL)
    assert hotkeys._handle_key(0x31, True)
    assert fired == ["easy"]


def test_mouse_button_binding() -> None:
    hotkeys, _user32, fired = _hotkeys({"show_answer": "Caps+Mouse5"})
    assert not hotkeys._handle_key(VK_XBUTTON2, True)
    assert hotkeys._handle_key(VK_CAPITAL, True)
    assert hotkeys._handle_key(VK_XBUTTON2, True)
    assert hotkeys._handle_key(VK_XBUTTON2, False)
    assert hotkeys._handle_key(VK_CAPITAL, False)
    assert fired == ["show_answer"]
    assert hotkeys._needs_mouse_hook()
