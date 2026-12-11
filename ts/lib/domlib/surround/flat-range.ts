// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import { nodeIsComment, nodeIsElement, nodeIsText } from "@tslib/dom";
import { ascend } from "@tslib/node";

/**
 * Represents a subset of DOM ranges which can be called with `.surroundContents()`.
 */
export class FlatRange {
    private constructor(
        private first: ChildNode,
        private last: ChildNode,
    ) {}

    static fromNode(node: ChildNode): FlatRange {
        return new FlatRange(node, node);
    }

    /**
     * @remarks
     * Must be sibling flat ranges.
     */
    static merge(before: FlatRange, after: FlatRange): FlatRange {
        return new FlatRange(before.first, after.last);
    }

    get parent(): Node {
        return ascend(this.first);
    }

    get firstChild(): ChildNode {
        return this.first;
    }

    get lastChild(): ChildNode {
        return this.last;
    }

    /**
     * @see `fromNode`
     */
    select(node: ChildNode): void {
        this.first = node;
        this.last = node;
    }

    toDOMRange(): Range {
        const range = new Range();
        range.setStartBefore(this.first);
        range.setEndAfter(this.last);

        return range;
    }

    [Symbol.iterator](): Iterator<ChildNode, null, unknown> {
        const last = this.last;
        let next: ChildNode | null = this.first;

        return {
            next(): IteratorResult<ChildNode, null> {
                if (!next) {
                    return { value: null, done: true };
                }

                const value = next;
                next = value === last ? null : value.nextSibling;
                return { value, done: false };
            },
        };
    }

    toString(): string {
        let output = "";

        for (const node of [...this]) {
            if (nodeIsText(node)) {
                output += node.data;
            } else if (nodeIsComment(node)) {
                output += `<!--${node.data}-->`;
            } else if (nodeIsElement(node)) {
                output += node.outerHTML;
            }
        }

        return output;
    }
}
