# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from collections.abc import Iterator
from pathlib import Path

import pytest

from anki.collection import Collection
from anki.models import NotetypeDict
from anki.notes import Note
from aqt.addcards_legacy import _copy_fields


@pytest.fixture
def col(tmp_path: Path) -> Iterator[Collection]:
    col = Collection(str(tmp_path / "collection.anki2"))
    yield col
    col.close()


def _basic_note(col: Collection) -> tuple[Note, NotetypeDict]:
    notetype = col.models.by_name("Basic")
    assert notetype is not None
    note = col.new_note(notetype)
    note.fields = ["foo", "bar"]
    return note, notetype


def _add_field(col: Collection, notetype: NotetypeDict, name: str, ord: int) -> None:
    field = col.models.new_field(name)
    col.models.add_field(notetype, field)
    col.models.reposition_field(notetype, field, ord)


def _items_after_copy(
    col: Collection, old_note: Note, notetype: NotetypeDict
) -> list[tuple[str, str]]:
    new_note = col.new_note(notetype)
    _copy_fields(old_note, new_note)
    return new_note.items()


@pytest.mark.parametrize("added_field", ["C", "Back"])
def test_copy_fields_keeps_text_in_renamed_field_when_field_is_added_before_it(
    col: Collection, added_field: str
) -> None:
    old_note, notetype = _basic_note(col)
    col.models.rename_field(notetype, notetype["flds"][1], "B")
    _add_field(col, notetype, added_field, 1)
    col.models.update_dict(notetype)

    assert _items_after_copy(col, old_note, notetype) == [
        ("Front", "foo"),
        (added_field, ""),
        ("B", "bar"),
    ]


def test_copy_fields_matches_name_then_position_when_notetype_is_different(
    col: Collection,
) -> None:
    old_note, notetype = _basic_note(col)
    # the copied fields keep their IDs
    other = col.models.copy(notetype)
    col.models.rename_field(other, other["flds"][1], "Text")
    col.models.rename_field(other, other["flds"][0], "Back")
    col.models.update_dict(other)

    assert _items_after_copy(col, old_note, other) == [("Back", "bar"), ("Text", "foo")]


def test_copy_fields_matches_name_then_position_when_fields_have_no_ids(
    col: Collection,
) -> None:
    old_note, notetype = _basic_note(col)
    for _, field in old_note._fmap.values():
        field["id"] = None
    col.models.rename_field(notetype, notetype["flds"][0], "A")
    col.models.update_dict(notetype)

    assert _items_after_copy(col, old_note, notetype) == [("A", "foo"), ("Back", "bar")]
