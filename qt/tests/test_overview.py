# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from unittest.mock import MagicMock, patch

import pytest

from aqt.overview import Overview


@pytest.mark.parametrize(
    ("experiment", "shift", "web"),
    [
        (False, False, False),
        (False, True, True),
        (True, False, True),
        (True, True, False),
    ],
)
def test_study_more_opens_web_screen_according_to_experiment_and_shift(
    experiment: bool, shift: bool, web: bool
) -> None:
    overview = MagicMock()
    overview.mw.col.experiment_enabled.return_value = experiment

    with (
        patch("aqt.overview.KeyboardModifiersPressed") as modifiers,
        patch("aqt.customstudy.CustomStudy.fetch_data_and_show") as qt_screen,
        patch(
            "aqt.customstudy_web.CustomStudyWebDialog.fetch_data_and_show"
        ) as web_screen,
    ):
        modifiers.return_value.shift = shift
        Overview.onStudyMore(overview)

    assert web_screen.called == web
    assert qt_screen.called != web
