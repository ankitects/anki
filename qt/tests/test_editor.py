# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from typing import cast
from unittest.mock import MagicMock, patch

import pytest

from aqt.editor import NewEditor


def make_editor(nid: int | None) -> NewEditor:
    editor = cast(NewEditor, MagicMock(spec=NewEditor))
    editor._ready = True
    editor.nid = nid
    editor.web = MagicMock()
    editor.widget = MagicMock()
    editor.mw = MagicMock()
    editor.mw.reviewer.card = None
    return editor


def load_note_and_run_callback(editor: NewEditor, focus_to: int | None) -> None:
    NewEditor.load_note(editor, mid=1, focus_to=focus_to)
    _js, callback = cast(MagicMock, editor.web.evalWithCallback).call_args.args
    callback(None)


@pytest.mark.parametrize("nid", [None, 123])
@patch("aqt.editor.gui_hooks")
def test_load_note_focuses_webview_when_requested(
    _gui_hooks: MagicMock, nid: int | None
) -> None:
    # A new note in the Add screen has no nid yet, but still needs keyboard focus.
    editor = make_editor(nid)

    load_note_and_run_callback(editor, focus_to=0)

    cast(MagicMock, editor.web.setFocus).assert_called_once_with()


@pytest.mark.parametrize("nid", [None, 123])
@patch("aqt.editor.gui_hooks")
def test_load_note_does_not_focus_webview_without_focus_to(
    _gui_hooks: MagicMock, nid: int | None
) -> None:
    editor = make_editor(nid)

    load_note_and_run_callback(editor, focus_to=None)

    cast(MagicMock, editor.web.setFocus).assert_not_called()


@patch("aqt.editor.gui_hooks")
def test_load_note_fires_hook_only_for_existing_notes(gui_hooks: MagicMock) -> None:
    new_note_editor = make_editor(None)
    load_note_and_run_callback(new_note_editor, focus_to=0)
    gui_hooks.editor_did_load_note.assert_not_called()

    existing_note_editor = make_editor(123)
    load_note_and_run_callback(existing_note_editor, focus_to=0)
    gui_hooks.editor_did_load_note.assert_called_once_with(existing_note_editor)
