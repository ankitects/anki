# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

"""Experimental web version of the Custom Study screen (see aqt.customstudy)."""

from __future__ import annotations

import aqt
import aqt.main
from anki.collection import Collection
from anki.decks import DeckId
from aqt.operations import QueryOp
from aqt.qt import QDialog, QVBoxLayout
from aqt.utils import disable_help_button, restoreGeom, saveGeom, tr
from aqt.webview import AnkiWebView, AnkiWebViewKind


class CustomStudyWebDialog(QDialog):
    GEOMETRY_KEY = "customStudyWeb"
    silentlyClose = True

    @staticmethod
    def fetch_data_and_show(mw: aqt.main.AnkiQt) -> None:
        def fetch_data(col: Collection) -> tuple[DeckId, int]:
            deck_id = col.decks.get_current_id()
            # the page fetches the defaults itself; asking here too means that a
            # failure is reported as an error before the window opens
            col.sched.custom_study_defaults(deck_id)
            # not part of CustomStudyDefaults, so it is passed to the page
            return (deck_id, col.decks.card_count(deck_id, True))

        def show_dialog(data: tuple[DeckId, int]) -> None:
            CustomStudyWebDialog(mw, *data)

        QueryOp(
            parent=mw, op=fetch_data, success=show_dialog
        ).with_progress().run_in_background()

    def __init__(self, mw: aqt.main.AnkiQt, deck_id: DeckId, card_count: int) -> None:
        "Don't call this directly; use CustomStudyWebDialog.fetch_data_and_show()."
        QDialog.__init__(self, mw)
        self.mw = mw
        self._setup_ui(deck_id, card_count)
        self.open()
        # the web view is still hidden while loading, so Qt would not focus it,
        # and Enter would not reach the page
        assert self.web is not None
        self.web.setFocus()

    def _setup_ui(self, deck_id: DeckId, card_count: int) -> None:
        self.mw.garbage_collect_on_dialog_finish(self)
        self.setMinimumSize(400, 400)
        disable_help_button(self)
        restoreGeom(self, self.GEOMETRY_KEY, default_size=(500, 600))

        self.web: AnkiWebView | None = AnkiWebView(kind=AnkiWebViewKind.CUSTOM_STUDY)
        self.web.setVisible(False)
        self.web.load_sveltekit_page(f"custom-study/{deck_id}/{card_count}")
        layout = QVBoxLayout()
        layout.setContentsMargins(0, 0, 0, 0)
        layout.addWidget(self.web)
        self.setLayout(layout)

        self.setWindowTitle(tr.actions_custom_study())

    def reject(self) -> None:
        # reached via Escape, the close button, and the page's "close" command
        if self.web:
            self.web.cleanup()
            self.web = None
        saveGeom(self, self.GEOMETRY_KEY)
        QDialog.reject(self)
