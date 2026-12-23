# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from types import SimpleNamespace

import pytest

from aqt.browser.table import CellRow
from aqt.browser.table.model import DataModel
from aqt.browser.table.table import Table
from aqt.qt import (
    QAbstractTableModel,
    QItemSelection,
    QItemSelectionModel,
    QModelIndex,
    Qt,
    QTableView,
)

# CardId has to come after DataModel. Importing anki.cards first re-enters
# cards.py through hooks_gen before Card is defined.
from anki.cards import CardId  # isort: skip

COLUMNS = 3


class _CountingModel(DataModel):
    flags_calls = 0

    def flags(self, index: QModelIndex) -> Qt.ItemFlag:
        self.flags_calls += 1
        return super().flags(index)

    def headerData(
        self, section: int, orientation: Qt.Orientation, role: int = 0
    ) -> str | None:
        # The stub state has no column labels.
        return None


def _model(rows: int, disabled: tuple[int, ...] = ()) -> _CountingModel:
    # flags() and count_enabled_cells() only read the items, the cached rows and
    # the number of columns, so skip the collection and main window setup.
    model = _CountingModel.__new__(_CountingModel)
    QAbstractTableModel.__init__(model)
    model._items = [CardId(row) for row in range(rows)]
    model._rows = {CardId(row): CellRow.disabled(COLUMNS, "") for row in disabled}
    model._state = SimpleNamespace(active_columns=["column"] * COLUMNS)
    model._block_updates = False
    model._stale_cutoff = 0.0
    return model


def _rows(model: DataModel, top: int, bottom: int) -> QItemSelection:
    return QItemSelection(model.index(top, 0), model.index(bottom, COLUMNS - 1))


@pytest.mark.parametrize(
    ("ranges", "disabled"),
    [
        pytest.param([(2, 2)], (), id="single-row"),
        pytest.param([(0, 9)], (), id="all-rows"),
        pytest.param([(0, 2), (5, 7)], (), id="several-ranges"),
        pytest.param([(0, 9)], (1, 4, 9), id="with-disabled-rows"),
        pytest.param([(1, 1)], (1,), id="only-disabled-row"),
        pytest.param([], (), id="empty"),
    ],
)
def test_count_enabled_cells_matches_selection_indexes(
    qapp, ranges: list[tuple[int, int]], disabled: tuple[int, ...]
) -> None:
    model = _model(10, disabled)
    selection = QItemSelection()
    for top, bottom in ranges:
        selection.merge(
            _rows(model, top, bottom), QItemSelectionModel.SelectionFlag.Select
        )

    assert model.count_enabled_cells(selection) == len(selection.indexes())


@pytest.fixture
def no_modifiers(qapp, mw) -> None:
    # KeyboardModifiersPressed reads the keys from mw.app.
    mw.app = qapp


def _table(model: DataModel) -> tuple[Table, QItemSelectionModel]:
    table = Table.__new__(Table)
    table._model = model
    table._len_selection = 0
    table._selected_rows = None
    table.browser = SimpleNamespace(on_all_or_selected_rows_changed=lambda: None)
    table._view = QTableView()
    table._view.setModel(model)
    selection_model = QItemSelectionModel(model)
    table._view.setSelectionModel(selection_model)
    selection_model.selectionChanged.connect(table._on_selection_changed)
    return table, selection_model


def test_len_selection_follows_selection_changes(no_modifiers) -> None:
    model = _model(10, disabled=(4,))
    table, selection_model = _table(model)
    flag = QItemSelectionModel.SelectionFlag
    steps = [
        (_rows(model, 2, 2), flag.ClearAndSelect),  # click
        (_rows(model, 0, 9), flag.Select),  # Ctrl+A
        (_rows(model, 6, 6), flag.Deselect),  # Ctrl+click on a selected row
        (_rows(model, 7, 7), flag.ClearAndSelect),  # click another row
        (QItemSelection(), flag.Clear),
    ]

    for selection, command in steps:
        selection_model.select(selection, command)
        assert table.len_selection() == len(selection_model.selectedRows())


def test_len_selection_skips_flags_per_cell_when_selecting_without_modifiers(
    no_modifiers,
) -> None:
    rows = 1_000
    model = _model(rows)
    table, selection_model = _table(model)

    selection_model.select(
        _rows(model, 0, rows - 1), QItemSelectionModel.SelectionFlag.ClearAndSelect
    )

    assert table.len_selection() == rows
    # selectedRows() and selection.indexes() call flags() once per cell.
    assert model.flags_calls < rows
