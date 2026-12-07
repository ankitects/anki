# Copyright: Anki Software, LLC and contributors
# License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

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
    parent_widget = QWidget()
    taglimit = TagLimit(parent_widget, included + excluded, lambda _: None)

    assert tag_labels(included + excluded) == [
        taglimit.form.activeList.item(i).text()
        for i in range(taglimit.form.activeList.count())
    ]
    assert tag_labels(included + excluded) == [
        taglimit.form.inactiveList.item(i).text()
        for i in range(taglimit.form.inactiveList.count())
    ]
    assert tag_labels(included) == [
        item.text() for item in taglimit.form.activeList.selectedItems()
    ]
    assert tag_labels(excluded) == [
        item.text() for item in taglimit.form.inactiveList.selectedItems()
    ]
