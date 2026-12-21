# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from collections.abc import Iterator
from pathlib import Path

import pytest

from anki.collection import Collection
from anki.decks import DeckId
from aqt.browser.table.table import Table
from aqt.qt import QAbstractItemView, QItemSelectionModel, QTableView, QWidget


class BrowserStub(QWidget):
    """The parts of the browser the table calls back into."""

    def __init__(self, col: Collection) -> None:
        super().__init__()
        self.col = col

    def on_all_or_selected_rows_changed(self) -> None:
        pass

    def on_current_row_changed(self) -> None:
        pass


@pytest.fixture
def col(tmp_path: Path) -> Iterator[Collection]:
    col = Collection(str(tmp_path / "collection.anki2"))
    col.set_browser_card_columns(["noteFld", "deck"])
    basic = col.models.by_name("Basic")
    for i in range(3):
        note = col.new_note(basic)
        note["Front"] = f"note {i}"
        col.add_note(note, DeckId(1))
    yield col
    col.close()


@pytest.fixture
def table_and_view(qapp, col: Collection) -> tuple[Table, QTableView]:
    browser = BrowserStub(col)
    table = Table(browser)
    view = QTableView(browser)
    # as configured in the browser's .ui file
    view.setSelectionBehavior(QAbstractItemView.SelectionBehavior.SelectRows)
    table.set_view(view)
    table.search("")
    return table, view


def selected_rows(view: QTableView) -> list[int]:
    selection_model = view.selectionModel()
    assert selection_model is not None
    return sorted(index.row() for index in selection_model.selectedRows())


@pytest.mark.parametrize(
    ("column", "checked"), [("answer", True), ("deck", False)], ids=["show", "hide"]
)
def test_column_toggle_keeps_selected_rows_and_their_count(
    table_and_view: tuple[Table, QTableView], column: str, checked: bool
) -> None:
    table, view = table_and_view
    view.selectRow(1)

    table._on_column_toggled(checked, column)

    assert selected_rows(view) == [1]
    assert table.len_selection() == 1


def test_column_toggle_then_deselecting_the_only_row_leaves_nothing_selected(
    table_and_view: tuple[Table, QTableView],
) -> None:
    table, view = table_and_view
    selection_model = view.selectionModel()
    assert selection_model is not None
    view.selectRow(1)
    table._on_column_toggled(True, "answer")
    view.selectRow(2)

    selection_model.select(
        view.model().index(2, 0),
        QItemSelectionModel.SelectionFlag.Toggle
        | QItemSelectionModel.SelectionFlag.Rows,
    )

    assert table.len_selection() == 0
    assert table.get_single_selected_card() is None
