//! PowerShell, after CodeMirror's `powershell` mode.

use crate::stream::{Kind, Line, Mode, is_word, regex};

#[derive(Default)]
pub struct PowerShell {
    state: State,
    /// The strings around the current code.
    around: Vec<Around>,
    brackets: isize,
}

#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Code,
    Comment,
    Variable,
    /// A variable in braces.
    Braces,
    Quoted(Text),
    /// At the `$` in a string.
    Dollar(Text),
}

#[derive(Clone, Copy)]
enum Text {
    /// In double quotes.
    Short,
    /// Between `@"` and `"@`, or the same with single quotes.
    Long(char),
}

struct Around {
    text: Text,
    /// The string goes on with this many open brackets, or right away.
    brackets: Option<isize>,
}

fn is_name(c: char) -> bool {
    is_word(c) || matches!(c, '-' | ':')
}

impl Mode for PowerShell {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        match self.state {
            State::Code => self.code(line),
            State::Comment => {
                let mut is_hash = false;
                while let Some(c) = line.next() {
                    if is_hash && c == '>' {
                        self.state = State::Code;
                        break;
                    }
                    is_hash = c == '#';
                }
                Some(Kind::Comment)
            }
            State::Variable => self.variable(line),
            State::Braces => {
                if line.skip_to('}') {
                    line.next();
                    self.state = State::Code;
                } else {
                    line.skip_to_end();
                }
                Some(Kind::Variable)
            }
            State::Quoted(Text::Short) => self.short_text(line),
            State::Quoted(Text::Long(quote)) => self.long_text(line, quote),
            State::Dollar(text) => self.dollar(line, text),
        }
    }
}

impl PowerShell {
    fn code(&mut self, line: &mut Line) -> Option<Kind> {
        let goes_on =
            |around: &mut Around| around.brackets.is_none_or(|count| count == self.brackets);
        if let Some(around) = self.around.pop_if(goes_on) {
            self.state = State::Quoted(around.text);
            return self.token(line);
        }
        if line.eat_space() {
            return None;
        }
        if line.eat('(') {
            self.brackets += 1;
            return Some(Kind::Punctuation);
        }
        if line.eat(')') {
            self.brackets -= 1;
            return Some(Kind::Punctuation);
        }
        let patterns = [
            (
                regex!(i concat!(
                    "^(begin|break|catch|continue|data|default|do|dynamicparam|else|elseif|",
                    "end|exit|filter|finally|for|foreach|from|function|if|in|param|process|",
                    r"return|switch|throw|trap|try|until|where|while)(?=[^A-Za-z\d\-_]|$)",
                )),
                Kind::Keyword,
            ),
            (
                regex!(i concat!(
                    r"^((0x[\da-f]+)|((\d+\.\d+|\d\.|\.\d+|",
                    r"\d+)(e[\+\-]?\d+)?))[ld]?([kmgtp]b)?",
                )),
                Kind::Number,
            ),
            (
                regex!(i concat!(
                    "^(-(f|b?not|[ic]?split|join|is(not)?|as|[ic]?(eq|ne|[gl][te])|",
                    r"[ic]?(not)?(like|match|contains)|[ic]?replace|b?(and|or|xor))\b|",
                    r"[+\-*\/%]=|\+\+|--|\.\.|[+\-*&^%:=!|\/]|<(?!#)|(?!#)>)",
                )),
                Kind::Operator,
            ),
            (
                regex!(i concat!(
                    r"^([A-Z]:|%|\?|(Add-(Computer|Content|History|Member|PSSnapin|Type)|",
                    "Checkpoint-Computer|Clear-(Content|EventLog|History|Host|",
                    "Item(Property)?|Variable)|Compare-Object|Complete-Transaction|",
                    "Connect-PSSession|ConvertFrom-(Csv|Json|SecureString|StringData)|",
                    "Convert-Path|ConvertTo-(Csv|Html|Json|SecureString|Xml)|",
                    "Copy-Item(Property)?|Debug-Process|Disable-(ComputerRestore|",
                    "PSBreakpoint|PSRemoting|PSSessionConfiguration)|Disconnect-PSSession|",
                    "Enable-(ComputerRestore|PSBreakpoint|PSRemoting|PSSessionConfiguration)|",
                    "(Enter|Exit)-PSSession|Export-(Alias|Clixml|Console|Counter|Csv|",
                    "FormatData|ModuleMember|PSSession)|ForEach-Object|Format-(Custom|List|",
                    "Table|Wide)|Get-(Acl|Alias|AuthenticodeSignature|ChildItem|Command|",
                    "ComputerRestorePoint|Content|ControlPanelItem|Counter|Credential|",
                    "Culture|Date|Event|EventLog|EventSubscriber|ExecutionPolicy|FormatData|",
                    "Help|History|Host|HotFix|Item|ItemProperty|Job|Location|Member|Module|",
                    "PfxCertificate|Process|PSBreakpoint|PSCallStack|PSDrive|PSProvider|",
                    "PSSession|PSSessionConfiguration|PSSnapin|Random|Service|TraceSource|",
                    "Transaction|TypeData|UICulture|Unique|Variable|Verb|WinEvent|WmiObject)|",
                    "Group-Object|Import-(Alias|Clixml|Counter|Csv|LocalizedData|Module|",
                    "PSSession)|ImportSystemModules|Invoke-(Command|Expression|History|Item|",
                    "RestMethod|WebRequest|WmiMethod)|Join-Path|Limit-EventLog|",
                    "Measure-(Command|Object)|Move-Item(Property)?|New-(Alias|Event|EventLog|",
                    "Item(Property)?|Module|ModuleManifest|Object|PSDrive|PSSession|",
                    "PSSessionConfigurationFile|PSSessionOption|PSTransportOption|Service|",
                    "TimeSpan|Variable|WebServiceProxy|WinEvent)|Out-(Default|File|GridView|",
                    "Host|Null|Printer|String)|Pause|(Pop|Push)-Location|Read-Host|",
                    "Receive-(Job|PSSession)|Register-(EngineEvent|ObjectEvent|",
                    "PSSessionConfiguration|WmiEvent)|Remove-(Computer|Event|EventLog|",
                    "Item(Property)?|Job|Module|PSBreakpoint|PSDrive|PSSession|PSSnapin|",
                    "TypeData|Variable|WmiObject)|Rename-(Computer|Item(Property)?)|",
                    "Reset-ComputerMachinePassword|Resolve-Path|Restart-(Computer|Service)|",
                    "Restore-Computer|Resume-(Job|Service)|Save-Help|Select-(Object|String|",
                    "Xml)|Send-MailMessage|Set-(Acl|Alias|AuthenticodeSignature|Content|Date|",
                    "ExecutionPolicy|Item(Property)?|Location|PSBreakpoint|PSDebug|",
                    "PSSessionConfiguration|Service|StrictMode|TraceSource|Variable|",
                    "WmiInstance)|Show-(Command|ControlPanelItem|EventLog)|Sort-Object|",
                    "Split-Path|Start-(Job|Process|Service|Sleep|Transaction|Transcript)|",
                    "Stop-(Computer|Job|Process|Service|Transcript)|Suspend-(Job|Service)|",
                    "TabExpansion2|Tee-Object|Test-(ComputerSecureChannel|Connection|",
                    "ModuleManifest|Path|PSSessionConfigurationFile)|Trace-Command|",
                    "Unblock-File|Undo-Transaction|Unregister-(Event|PSSessionConfiguration)|",
                    "Update-(FormatData|Help|List|TypeData)|Use-Transaction|Wait-(Event|Job|",
                    "Process)|Where-Object|Write-(Debug|Error|EventLog|Host|Output|Progress|",
                    "Verbose|Warning)|cd|help|mkdir|more|oss|prompt|ac|asnp|cat|cd|chdir|clc|",
                    "clear|clhy|cli|clp|cls|clv|cnsn|compare|copy|cp|cpi|cpp|cvpa|dbp|del|",
                    "diff|dir|dnsn|ebp|echo|epal|epcsv|epsn|erase|etsn|exsn|fc|fl|foreach|ft|",
                    "fw|gal|gbp|gc|gci|gcm|gcs|gdr|ghy|gi|gjb|gl|gm|gmo|gp|gps|group|gsn|",
                    "gsnp|gsv|gu|gv|gwmi|h|history|icm|iex|ihy|ii|ipal|ipcsv|ipmo|ipsn|irm|",
                    "ise|iwmi|iwr|kill|lp|ls|man|md|measure|mi|mount|move|mp|mv|nal|ndr|ni|",
                    "nmo|npssc|nsn|nv|ogv|oh|popd|ps|pushd|pwd|r|rbp|rcjb|rcsn|rd|rdr|ren|ri|",
                    "rjb|rm|rmdir|rmo|rni|rnp|rp|rsn|rsnp|rujb|rv|rvpa|rwmi|sajb|sal|saps|",
                    "sasv|sbp|sc|select|set|shcm|si|sl|sleep|sls|sort|sp|spjb|spps|spsv|",
                    r"start|sujb|sv|swmi|tee|trcm|type|where|wjb|write)|\$([$?^_]|Args|",
                    "ConfirmPreference|ConsoleFileName|DebugPreference|Error|",
                    "ErrorActionPreference|ErrorView|ExecutionContext|FormatEnumerationLimit|",
                    "Home|Host|Input|MaximumAliasCount|MaximumDriveCount|MaximumErrorCount|",
                    "MaximumFunctionCount|MaximumHistoryCount|MaximumVariableCount|",
                    "MyInvocation|NestedPromptLevel|OutputEncoding|Pid|Profile|",
                    "ProgressPreference|PSBoundParameters|PSCommandPath|PSCulture|",
                    "PSDefaultParameterValues|PSEmailServer|PSHome|PSScriptRoot|",
                    "PSSessionApplicationName|PSSessionConfigurationName|PSSessionOption|",
                    "PSUICulture|PSVersionTable|Pwd|ShellId|StackTrace|VerbosePreference|",
                    "WarningPreference|WhatIfPreference|Event|EventArgs|EventSubscriber|",
                    "Sender|Matches|Ofs|ForEach|LastExitCode|PSCmdlet|PSItem|PSSenderInfo|",
                    r"This|true|false|null))(?=[^A-Za-z\d\-_]|$)",
                )),
                Kind::Builtin,
            ),
            (regex!(r"[\[\]{},;`\\\.]|@[({]"), Kind::Punctuation),
            (regex!(r"^[A-Za-z\_][A-Za-z\-\_\d]*\b"), Kind::Variable),
        ];
        for (pattern, kind) in patterns {
            if line.eat_pattern(pattern) {
                return Some(kind);
            }
        }
        match line.next()? {
            '\'' => {
                while let Some(c) = line.next() {
                    if c == '\'' && !line.eat('\'') {
                        return Some(Kind::String);
                    }
                }
                Some(Kind::Invalid)
            }
            '$' => self.variable(line),
            '"' => self.short_text(line),
            '<' if line.eat('#') => {
                self.state = State::Comment;
                self.token(line)
            }
            '#' => {
                line.skip_to_end();
                Some(Kind::Comment)
            }
            '@' => {
                let quote = line.eat_if(|c| matches!(c, '"' | '\''));
                match (quote, line.peek()) {
                    (Some(quote), None) => {
                        self.state = State::Quoted(Text::Long(quote));
                        self.token(line)
                    }
                    (_, Some('(' | '{')) => Some(Kind::Punctuation),
                    (_, Some(c)) if is_name(c) => self.variable(line),
                    _ => Some(Kind::Invalid),
                }
            }
            _ => Some(Kind::Invalid),
        }
    }

    fn short_text(&mut self, line: &mut Line) -> Option<Kind> {
        while let Some(c) = line.peek() {
            if c == '$' {
                self.state = State::Dollar(Text::Short);
                return Some(Kind::String);
            }
            line.next();
            if c == '`' {
                line.next();
            } else if c == '"' && !line.eat('"') {
                self.state = State::Code;
                return Some(Kind::String);
            }
        }
        Some(Kind::Invalid)
    }

    fn long_text(&mut self, line: &mut Line, quote: char) -> Option<Kind> {
        if line.is_at_start() && line.eat_text(&String::from_iter([quote, '@'])) {
            self.state = State::Code;
        } else if quote == '"' {
            while let Some(c) = line.peek() {
                if c == '$' {
                    self.state = State::Dollar(Text::Long(quote));
                    break;
                }
                line.next();
                if c == '`' {
                    line.next();
                }
            }
        } else {
            line.skip_to_end();
        }
        Some(Kind::String)
    }

    fn dollar(&mut self, line: &mut Line, text: Text) -> Option<Kind> {
        if line.eat_text("$(") {
            let brackets = Some(self.brackets);
            self.around.push(Around { text, brackets });
            self.state = State::Code;
            self.brackets += 1;
            return Some(Kind::Punctuation);
        }
        line.next();
        self.around.push(Around {
            text,
            brackets: None,
        });
        self.state = State::Variable;
        self.variable(line)
    }

    fn variable(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat('{') {
            self.state = State::Braces;
            return self.token(line);
        }
        self.state = State::Code;
        if line.eat_while(is_name) {
            Some(Kind::Variable)
        } else {
            Some(Kind::Invalid)
        }
    }
}
