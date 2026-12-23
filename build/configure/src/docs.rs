// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
use anyhow::Result;
use ninja_gen::docs::cog_render;
use ninja_gen::docs::CogFiles;
use ninja_gen::docs::CogRender;
use ninja_gen::docs::DocsCopy;
use ninja_gen::glob;
use ninja_gen::inputs;
use ninja_gen::node::Prettier;
use ninja_gen::Build;

pub fn check_docs(build: &mut Build) -> Result<()> {
    docs_release(build)?;
    cog_render(
        build,
        "docs",
        inputs![glob!["docs/*.md"], glob!["docs-site/*.mdx"]],
        inputs![
            glob!["docs-site/developers/**/*.mdx"],
            "pylib/tools/genhooks.py",
            "tools/mintlify_hooks.py",
            "tools/auto_update_untranslated.py",
            "docs/cogdocs.py",
        ],
    )
}

const LOCALES: &str = "ar,de,es,fr,id,it,ja,pl,pt,ru,uk,uz,zh-Hans";

fn docs_release(build: &mut Build) -> Result<()> {
    let english = inputs![
        glob!["docs-site/*.mdx"],
        glob!["docs-site/{addons,ankimobile,developers,faqs,manual,releases,translators}/**/*.mdx"],
    ];
    // Generated pages can be cleaned up while stamps remain. Force each
    // release step, since rewriting an empty stamp may leave its mtime unchanged.
    const FORCE: &str = "force_docs_release";
    build.add_dependency(FORCE, inputs![]);
    build.add_action(
        "docs:release:copy",
        DocsCopy {
            inputs: &inputs![&english, FORCE],
            locale: LOCALES,
            check_only: false,
        },
    )?;
    // Disabled until we have enough translation interest to justify pre-filling all
    // the untranslated pages
    /* build.add_action(
        "check:format:docs:copy",
        DocsCopy {
            inputs: &english,
            locale: LOCALES,
            check_only: true,
        },
    )?; */

    // Split by locale to stay within the command line length limit.
    let pages = build.expand_inputs(&english);
    for locale in LOCALES.split(',') {
        let localized = pages
            .iter()
            .map(|path| {
                let path = path.replace('\\', "/");
                let relative = path.strip_prefix("docs-site/").unwrap();
                format!("docs-site/{locale}/{relative}")
            })
            .collect();
        build.add_action(
            format!("docs:release:cog:{locale}"),
            CogRender {
                inputs: CogFiles::Generated(localized),
                deps: &inputs![
                    ":docs:release:copy",
                    "tools/auto_update_untranslated.py",
                    FORCE
                ],
                check_only: false,
            },
        )?;
    }
    // Format the completed pages on the mintlify-docs branch.
    build.add_action(
        "docs:release:copy:prettier",
        Prettier {
            inputs: inputs![":docs:release:cog", FORCE],
            pattern: "docs-site/**/*.mdx",
            check_only: false,
        },
    )
}
