# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

from unittest.mock import MagicMock

from anki.scheduler_pb2 import CustomStudyDefaultsResponse
from aqt.qt import QWidget
from aqt.taglimit import TagLimit


def test_active_and_inactive_lists_are_populated(qapp) -> None:
    def tag_labels(tags: list[CustomStudyDefaultsResponse.Tag]) -> None:
        return [tag.name.replace("_", " ") for tag in tags]

    included = [
        CustomStudyDefaultsResponse.Tag(
            name=f"included_{i}", include=True, exclude=False
        )
        for i in range(5)
    ]
    excluded = [
        CustomStudyDefaultsResponse.Tag(
            name=f"excluded_{i}", include=False, exclude=True
        )
        for i in range(10)
    ]
    neither = [
        CustomStudyDefaultsResponse.Tag(
            name=f"neither_{i}", include=False, exclude=False
        )
        for i in range(20)
    ]
    parent_widget = QWidget()
    taglimit = TagLimit(parent_widget, included + excluded + neither, lambda _: None)

    assert tag_labels(included + excluded + neither) == [
        taglimit.form.activeList.item(i).text()
        for i in range(taglimit.form.activeList.count())
    ]
    assert tag_labels(included + excluded + neither) == [
        taglimit.form.inactiveList.item(i).text()
        for i in range(taglimit.form.inactiveList.count())
    ]
    assert tag_labels(included) == [
        item.text() for item in taglimit.form.activeList.selectedItems()
    ]
    assert tag_labels(excluded) == [
        item.text() for item in taglimit.form.inactiveList.selectedItems()
    ]


def test_additem_not_used(qapp, mocker) -> None:
    """
    Qt 6.11 has a bug where memory usage grows exponentially on macOS with each QListWidget.addItem() call (#6115).
    TODO: confirm if the issue is fixed in newer releases and remove this test.
    """
    tags = [
        CustomStudyDefaultsResponse.Tag(name=str(i), include=True, exclude=False)
        for i in range(5)
    ]
    parent_widget = QWidget()
    add_item_mock = mocker.patch("PyQt6.QtWidgets.QListWidget.addItem", MagicMock())
    TagLimit(parent_widget, tags, lambda _: None)
    add_item_mock.assert_not_called()
