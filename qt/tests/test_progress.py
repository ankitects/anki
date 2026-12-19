# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from typing import Any, cast
from unittest.mock import MagicMock, patch

from aqt.progress import ProgressManager
from aqt.qt import QCoreApplication, QEvent, Qt, QTimer, QWidget


class FakeMainWindow(QWidget):
    def __init__(self) -> None:
        super().__init__()
        self.app = MagicMock()
        self.taskman = MagicMock()


def timer_children(mw: QWidget) -> list[QTimer]:
    QCoreApplication.sendPostedEvents(None, QEvent.Type.DeferredDelete)
    return mw.findChildren(QTimer, options=Qt.FindChildOption.FindDirectChildrenOnly)


def test_finish_deletes_timers(qapp) -> None:
    mw = FakeMainWindow()
    progress = ProgressManager(cast(Any, mw))

    progress.start(label="test", parent=mw)
    assert len(timer_children(mw)) == 2

    progress.finish()
    assert timer_children(mw) == []


def test_shown_progress_deletes_timers(qapp) -> None:
    mw = FakeMainWindow()
    progress = ProgressManager(cast(Any, mw))

    progress.start(label="test", parent=mw)
    mw.app.focusWindow.return_value = mw
    # a fixed clock, so the window counts as just shown however slow the test runs
    with patch("aqt.progress.time.monotonic", return_value=1000.0):
        # what the show timer calls when it fires
        progress._on_show_timer()
        assert len(timer_children(mw)) == 1

        # the window was just shown, so finish() defers the cleanup to the taskman
        progress.finish()
    _task, on_done = mw.taskman.run_in_background.call_args.args
    on_done()
    assert timer_children(mw) == []
