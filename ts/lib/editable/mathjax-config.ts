// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

/**
 * Must be imported before "mathjax/es5/tex-svg-full", which reads this config
 * when it loads.
 *
 * The bundle's context menu writes its stylesheet with innerHTML (a Trusted
 * Types sink) as soon as it is constructed, which happens on startup whether
 * or not the menu is enabled. We never show it, as only the rendered SVG is
 * kept, so swap it for a stub with just what MathJax calls on it.
 */
const noop = (): void => undefined;

class NoMenu {
    isLoading = false;
    settings = {};
    menu = { store: { sort: noop } };
    addMenu = noop;
    checkComponent = noop;
}

const config = (globalThis.MathJax ??= {});
config.options = { ...config.options, MenuClass: NoMenu };
