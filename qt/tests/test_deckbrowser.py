# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from typing import cast
from unittest.mock import MagicMock, patch

from anki.decks import DeckId, DeckTreeNode
from aqt.deckbrowser import DeckBrowser, RenderData


def make_render_data(new_count: int = 0, studied_today: str = "") -> RenderData:
    return RenderData(
        tree=DeckTreeNode(deck_id=1, name="Default", new_count=new_count),
        current_deck_id=DeckId(1),
        studied_today=studied_today,
        sched_upgrade_required=False,
    )


def run_refresh_if_changed(browser: DeckBrowser, output: RenderData) -> None:
    """Run refresh_if_changed(), feeding `output` to the background op's callback."""
    with patch("aqt.deckbrowser.QueryOp") as query_op:
        DeckBrowser.refresh_if_changed(browser)
    success = query_op.call_args.kwargs["success"]
    success(output)


def make_browser(render_data: RenderData | None) -> DeckBrowser:
    browser = cast(DeckBrowser, MagicMock(spec=DeckBrowser))
    browser.mw = MagicMock()
    if render_data is not None:
        browser._render_data = render_data
    return browser


def test_refresh_if_changed_skips_unchanged_page() -> None:
    browser = make_browser(make_render_data(new_count=5, studied_today="a"))

    run_refresh_if_changed(browser, make_render_data(new_count=5, studied_today="a"))

    browser._DeckBrowser__renderPage.assert_not_called()  # type: ignore[attr-defined]


def test_refresh_if_changed_renders_when_counts_change() -> None:
    browser = make_browser(make_render_data(new_count=5))
    newer = make_render_data(new_count=6)

    run_refresh_if_changed(browser, newer)

    browser._DeckBrowser__renderPage.assert_called_once_with(None)  # type: ignore[attr-defined]
    assert browser._render_data == newer


def test_refresh_if_changed_renders_when_studied_today_changes() -> None:
    browser = make_browser(make_render_data(studied_today="Studied 3 cards"))
    newer = make_render_data(studied_today="Studied 0 cards")

    run_refresh_if_changed(browser, newer)

    browser._DeckBrowser__renderPage.assert_called_once_with(None)  # type: ignore[attr-defined]


def test_refresh_if_changed_renders_first_time() -> None:
    browser = make_browser(None)

    run_refresh_if_changed(browser, make_render_data())

    browser._DeckBrowser__renderPage.assert_called_once_with(None)  # type: ignore[attr-defined]
