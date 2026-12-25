/// A language that Paseo colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    JavaScript,
    Jsx,
    TypeScript,
    Tsx,
    /// C, C++ and Objective-C.
    Cpp,
    Json,
    Css,
    Scss,
    Html,
    Svelte,
    Astro,
    Vue,
    Xml,
    Java,
    Python,
    Go,
    Php,
    Yaml,
    Rust,
    Shell,
    Dockerfile,
    Swift,
    Dart,
    Diff,
    Ruby,
    Kotlin,
    Scala,
    Toml,
    Sql,
    Lua,
    Protobuf,
    PowerShell,
    /// Groovy and Gradle.
    Groovy,
    CMake,
    /// Properties and INI files.
    Properties,
    R,
    Perl,
    /// LaTeX and TeX.
    Latex,
    CSharp,
    Nix,
    /// Terraform and other HCL.
    Hcl,
    Elixir,
    Markdown,
    Mdx,
}

/// File extensions in Paseo's order. The languages of code blocks in markdown are looked up here too.
#[rustfmt::skip]
const EXTENSIONS: &[(&str, Language)] = &[
    ("js", Language::JavaScript),
    ("jsx", Language::Jsx),
    ("ts", Language::TypeScript),
    ("tsx", Language::Tsx),
    ("mjs", Language::JavaScript),
    ("cjs", Language::JavaScript),
    ("c", Language::Cpp),
    ("h", Language::Cpp),
    ("cc", Language::Cpp),
    ("cpp", Language::Cpp),
    ("cxx", Language::Cpp),
    ("hpp", Language::Cpp),
    ("hxx", Language::Cpp),
    ("m", Language::Cpp),
    ("mm", Language::Cpp),
    ("json", Language::Json),
    ("css", Language::Css),
    ("scss", Language::Scss),
    ("html", Language::Html),
    ("htm", Language::Html),
    ("svelte", Language::Svelte),
    ("astro", Language::Astro),
    ("vue", Language::Vue),
    ("xml", Language::Xml),
    ("java", Language::Java),
    ("py", Language::Python),
    ("go", Language::Go),
    ("php", Language::Php),
    ("yaml", Language::Yaml),
    ("yml", Language::Yaml),
    ("rs", Language::Rust),
    ("sh", Language::Shell),
    ("bash", Language::Shell),
    ("zsh", Language::Shell),
    ("dockerfile", Language::Dockerfile),
    ("swift", Language::Swift),
    ("dart", Language::Dart),
    ("diff", Language::Diff),
    ("patch", Language::Diff),
    ("rb", Language::Ruby),
    ("rbw", Language::Ruby),
    ("rake", Language::Ruby),
    ("gemspec", Language::Ruby),
    ("ru", Language::Ruby),
    ("jbuilder", Language::Ruby),
    ("podspec", Language::Ruby),
    ("thor", Language::Ruby),
    ("kt", Language::Kotlin),
    ("kts", Language::Kotlin),
    ("scala", Language::Scala),
    ("sc", Language::Scala),
    ("toml", Language::Toml),
    ("sql", Language::Sql),
    ("lua", Language::Lua),
    ("proto", Language::Protobuf),
    ("ps1", Language::PowerShell),
    ("psm1", Language::PowerShell),
    ("psd1", Language::PowerShell),
    ("groovy", Language::Groovy),
    ("gradle", Language::Groovy),
    ("cmake", Language::CMake),
    ("properties", Language::Properties),
    ("ini", Language::Properties),
    ("conf", Language::Properties),
    ("r", Language::R),
    ("pl", Language::Perl),
    ("pm", Language::Perl),
    ("tex", Language::Latex),
    ("sty", Language::Latex),
    ("cls", Language::Latex),
    ("cs", Language::CSharp),
    ("nix", Language::Nix),
    ("tf", Language::Hcl),
    ("tfvars", Language::Hcl),
    ("hcl", Language::Hcl),
    ("ex", Language::Elixir),
    ("exs", Language::Elixir),
    ("md", Language::Markdown),
    ("mdx", Language::Mdx),
];

const RUBY_FILES: &[&str] = &[
    "Gemfile",
    "Rakefile",
    "Guardfile",
    "Capfile",
    "Podfile",
    "Vagrantfile",
    "Brewfile",
    "Berksfile",
    "Thorfile",
    "Fastfile",
    "Appfile",
    "Dangerfile",
];

impl Language {
    /// Whether an editor indents a line anew when this was just typed in it. `before` goes from the start of the line
    /// to the caret.
    pub fn indents_anew(self, before: &str) -> bool {
        crate::languages::indenting::is_indented_anew(self, before)
    }

    /// The language of a file, by its name or path. A bare extension such as `ts` works too, but only without a
    /// folder, so that `src/ts` stays a file without one.
    pub fn of_file(path: &str) -> Option<Self> {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        if name.eq_ignore_ascii_case("dockerfile") {
            return Some(Self::Dockerfile);
        }
        if name == "CMakeLists.txt" {
            return Some(Self::CMake);
        }
        if RUBY_FILES.contains(&name) {
            return Some(Self::Ruby);
        }
        let extension = match name.rsplit_once('.') {
            Some((_, extension)) => extension,
            None if name.len() == path.len() => name,
            None => return None,
        };
        EXTENSIONS
            .iter()
            .find(|(known, _)| extension.eq_ignore_ascii_case(known))
            .map(|(_, language)| *language)
    }

    /// Every file extension that has a language, without the dot.
    pub fn extensions() -> impl Iterator<Item = &'static str> {
        EXTENSIONS.iter().map(|(extension, _)| *extension)
    }
}
