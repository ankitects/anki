# Copyright: Ankitects Pty Ltd and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

from aqt.reviewer import Reviewer


def _reviewer(state: str) -> tuple[Any, list[int], list[int]]:
    """A reviewer with just enough on it for the global shortcuts."""
    reviewer: Any = Reviewer.__new__(Reviewer)
    reviewer.mw = SimpleNamespace(state="review")
    reviewer.card = SimpleNamespace(id=1)
    reviewer.state = state
    graded: list[int] = []
    flipped: list[int] = []
    reviewer._answerCard = graded.append
    reviewer._getTypedAnswer = lambda: flipped.append(1)
    return reviewer, graded, flipped


def test_global_grade_needs_the_answer_side() -> None:
    reviewer, graded, flipped = _reviewer("question")
    # the front of the card can't be graded, and isn't flipped to grade it
    reviewer.answer_card_from_global_shortcut(3)
    assert graded == []
    assert flipped == []
    # nor can a card on its way out
    reviewer.state = "transition"
    reviewer.answer_card_from_global_shortcut(3)
    assert graded == []
    # the back of the card can
    reviewer.state = "answer"
    reviewer.answer_card_from_global_shortcut(3)
    assert graded == [3]


def test_global_grade_ignores_a_bad_ease_and_an_idle_window() -> None:
    reviewer, graded, _flipped = _reviewer("answer")
    reviewer.answer_card_from_global_shortcut(0)
    reviewer.answer_card_from_global_shortcut(5)
    assert graded == []
    reviewer.mw.state = "deckBrowser"
    reviewer.answer_card_from_global_shortcut(3)
    assert graded == []


def test_global_flip_only_from_the_question_side() -> None:
    reviewer, _graded, flipped = _reviewer("answer")
    reviewer.flip_card_from_global_shortcut()
    assert flipped == []
    reviewer.state = "question"
    reviewer.flip_card_from_global_shortcut()
    assert flipped == [1]
