# Copyright: Ankitects Pty Ltd and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

from aqt.pin_to_top import (
    VK_ADD,
    VK_CAPITAL,
    VK_CONTROL,
    VK_DECIMAL,
    VK_HOME,
    VK_LBUTTON,
    VK_MBUTTON,
    VK_NUMPAD0,
    VK_RETURN,
    VK_XBUTTON1,
    VK_XBUTTON2,
    WM_LBUTTONDOWN,
    WM_XBUTTONDOWN,
    WM_XBUTTONUP,
    GlobalReviewHotkeys,
    PinToTopSettings,
    _mouse_button,
    numpad_name,
    parse_shortcut,
    shortcut_has_modifier,
)


def test_parse_keyboard_shortcuts() -> None:
    shortcut = parse_shortcut("Ctrl+Alt+1")
    assert shortcut is not None
    assert shortcut.modifiers == {"ctrl", "alt"}
    assert shortcut.code == 0x31
    assert shortcut.extended is None
    assert not shortcut.is_mouse
    assert parse_shortcut("Ctrl+Bogus+1") is None
    assert parse_shortcut("") is None


def test_numpad_keys_are_their_own_keys() -> None:
    # the number row only; the pad's 3 is a different key
    row = parse_shortcut("Ctrl+Alt+3")
    pad = parse_shortcut("Ctrl+Alt+Num3")
    assert row is not None and pad is not None
    assert row.code == 0x33
    assert pad.code == VK_NUMPAD0 + 3
    assert pad.modifiers == {"ctrl", "alt"}
    # the pad's operators have codes of their own too, and a trailing "Num+"
    # is the pad's plus rather than a separator
    plus = parse_shortcut("Caps+Num+")
    assert plus is not None
    assert (plus.code, plus.modifiers) == (VK_ADD, {"caps"})
    point = parse_shortcut("Num.")
    assert point is not None and point.code == VK_DECIMAL
    assert parse_shortcut("NumBogus") is None


def test_numpad_shares_a_key_with_the_main_keyboard() -> None:
    # Enter and the navigation keys report one virtual key for both halves of
    # the keyboard, so they are separated by the extended-key flag
    main = parse_shortcut("Enter")
    pad = parse_shortcut("NumEnter")
    assert main is not None and pad is not None
    assert main.code == pad.code == VK_RETURN
    assert (main.extended, pad.extended) == (False, True)
    home = parse_shortcut("Home")
    pad_home = parse_shortcut("NumHome")
    assert home is not None and pad_home is not None
    assert home.code == pad_home.code == VK_HOME
    assert (home.extended, pad_home.extended) == (True, False)


def test_numpad_name() -> None:
    assert numpad_name("3") == "Num3"
    assert numpad_name("+") == "Num+"
    assert numpad_name("Enter") == "NumEnter"
    assert numpad_name("Del") == "NumDel"
    # only on the pad in the first place, so it keeps its own name
    assert numpad_name("Num Lock") == "Num Lock"
    assert parse_shortcut("Num Lock") is not None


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
    assert back.code == VK_XBUTTON1
    assert back.is_mouse
    assert not shortcut_has_modifier("Mouse4")
    middle = parse_shortcut("Caps+MiddleClick")
    assert middle is not None
    assert middle.code == VK_MBUTTON
    assert middle.modifiers == {"caps"}
    # a bare left or right click would take over the mouse
    assert parse_shortcut("LeftClick") is None
    assert parse_shortcut("RightClick") is None
    left = parse_shortcut("Ctrl+LeftClick")
    assert left is not None
    assert left.code == VK_LBUTTON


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
    hotkeys, _user32, fired = _hotkeys({"again": "Caps+1", "good": "Ctrl+1"})
    assert not hotkeys._handle_key(0x31, True)
    hotkeys._user32.held.add(VK_CONTROL)
    assert hotkeys._handle_key(0x31, True)
    assert fired == ["good"]


def test_numpad_binding_ignores_the_number_row() -> None:
    hotkeys, _user32, fired = _hotkeys({"again": "Num3", "good": "3"})
    assert hotkeys._handle_key(VK_NUMPAD0 + 3, True, False)
    assert hotkeys._handle_key(VK_NUMPAD0 + 3, False, False)
    assert hotkeys._handle_key(0x33, True, False)
    assert fired == ["again", "good"]


def test_shared_key_is_matched_on_the_extended_flag() -> None:
    hotkeys, _user32, fired = _hotkeys({"again": "Enter", "good": "NumEnter"})
    # the number pad's Enter is the extended one
    assert hotkeys._handle_key(VK_RETURN, True, True)
    assert hotkeys._handle_key(VK_RETURN, False, True)
    assert hotkeys._handle_key(VK_RETURN, True, False)
    assert hotkeys._handle_key(VK_RETURN, False, False)
    assert fired == ["good", "again"]
    # and a release we did not swallow is left alone
    assert not hotkeys._handle_key(VK_RETURN, False, True)


def test_unbound_half_of_a_shared_key_is_left_alone() -> None:
    hotkeys, _user32, fired = _hotkeys({"again": "NumHome"})
    # the main keyboard's Home, which the pad's binding must not take
    assert not hotkeys._handle_key(VK_HOME, True, True)
    assert hotkeys._handle_key(VK_HOME, True, False)
    assert fired == ["again"]


def test_mouse_button_binding() -> None:
    hotkeys, _user32, fired = _hotkeys({"show_answer": "Caps+Mouse5"})
    assert not hotkeys._handle_key(VK_XBUTTON2, True)
    assert hotkeys._handle_key(VK_CAPITAL, True)
    assert hotkeys._handle_key(VK_XBUTTON2, True)
    assert hotkeys._handle_key(VK_XBUTTON2, False)
    assert hotkeys._handle_key(VK_CAPITAL, False)
    assert fired == ["show_answer"]
    assert hotkeys._needs_mouse_hook()
