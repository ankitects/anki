// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
use anyhow::Result;

use crate::action::BuildAction;
use crate::build::FilesHandle;
use crate::hash::simple_hash;
use crate::input::space_separated;
use crate::input::BuildInput;
use crate::inputs;
use crate::Build;

#[derive(Hash)]
pub enum CogFiles<'a> {
    Sources(&'a BuildInput),
    Generated(Vec<String>),
}

pub struct CogRender<'a> {
    pub inputs: CogFiles<'a>,
    pub deps: &'a BuildInput,
    pub check_only: bool,
}

impl BuildAction for CogRender<'_> {
    fn command(&self) -> &str {
        "$cog -I . --markers \"<<<<cog >>>> <<<<end>>>>\" $mode $in $pages"
    }

    fn files(&mut self, build: &mut impl FilesHandle) {
        build.add_inputs("", self.deps);
        match &self.inputs {
            CogFiles::Sources(inputs) => build.add_inputs("in", inputs),
            // These pages may not exist until the copy step runs.
            CogFiles::Generated(pages) => build.add_variable("pages", space_separated(pages)),
        }
        build.add_inputs("cog", inputs![":pyenv:cog"]);
        build.add_variable(
            "mode",
            if self.check_only {
                "--check --diff"
            } else {
                "-r"
            },
        );

        let hash = simple_hash(&self.inputs);
        build.add_output_stamp(format!(
            "tests/cog_check.{}.{hash}",
            if self.check_only { "check" } else { "render" }
        ));
    }
}

pub fn cog_render(
    build: &mut Build,
    group: &str,
    inputs: BuildInput,
    deps: BuildInput,
) -> Result<()> {
    build.add_action(
        format!("check:format:cog:{group}"),
        CogRender {
            inputs: CogFiles::Sources(&inputs),
            deps: &deps,
            check_only: true,
        },
    )?;
    build.add_action(
        format!("format:cog:{group}"),
        CogRender {
            inputs: CogFiles::Sources(&inputs),
            deps: &deps,
            check_only: false,
        },
    )?;
    Ok(())
}

pub struct DocsCopy<'a> {
    pub inputs: &'a BuildInput,
    pub locale: &'a str,
    pub check_only: bool,
}

impl BuildAction for DocsCopy<'_> {
    fn command(&self) -> &str {
        "$pyenv_bin $script copy $locale $args"
    }

    fn files(&mut self, build: &mut impl FilesHandle) {
        build.add_inputs("pyenv_bin", inputs![":pyenv:bin"]);
        build.add_inputs("script", inputs!["tools/docs.py"]);
        build.add_variable("locale", self.locale);
        build.add_variable("args", if self.check_only { "--dry-run" } else { "" });

        // Localized pages are also source files checked by Prettier. Declaring
        // them as outputs would pull the release copy into ordinary checks.
        build.add_inputs("", self.inputs);
        let hash = simple_hash((self.locale, self.check_only));
        build.add_output_stamp(format!("tests/docs_copy_{hash}.stamp"));
    }
}
