# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from unittest.mock import MagicMock

from aqt.addons import check_for_updates


def test_update_check_does_not_use_collection() -> None:
    mgr = MagicMock()

    check_for_updates(mgr, MagicMock())

    run = mgr.mw.taskman.run_in_background
    run.assert_called_once()
    assert run.call_args.kwargs["uses_collection"] is False
