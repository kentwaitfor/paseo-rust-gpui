//! Perl, after CodeMirror's `perl` mode.

use crate::stream::{Kind, Line, Mode, is_digit, is_word, regex, words};

#[derive(Clone, Default)]
pub enum Perl {
    #[default]
    Code,
    Quoted(Quoted),
    /// Before the second part of something like `s{}{}`.
    BeforeQuoted(Quoted),
    /// Up to a line that is only this.
    Text(String),
}

#[derive(Clone, Copy)]
pub struct Quoted {
    /// Without one it never ends.
    end: Option<char>,
    /// The end of the part after this one.
    then: Option<char>,
    kind: Kind,
    /// Whether letters after it belong to it.
    has_modifiers: bool,
}

impl Quoted {
    fn new(end: Option<char>, kind: Kind) -> Self {
        Self {
            end,
            then: None,
            kind,
            has_modifiers: kind == Kind::SpecialString,
        }
    }
}

/// What a word or sign means to Perl.
fn meaning(word: &str) -> Option<Kind> {
    if words!("if elsif else while unless for foreach abs accept alarm atan2 bind binmode bless bootstrap \
        break caller chdir chmod chomp chop chown chr chroot close closedir connect continue cos \
        crypt dbmclose dbmopen default defined delete die do dump each endgrent endhostent endnetent \
        endprotoent endpwent endservent eof eval exec exists exit exp fcntl fileno flock fork format \
        formline getc getgrent getgrgid getgrnam gethostbyaddr gethostbyname gethostent getlogin \
        getnetbyaddr getnetbyname getnetent getpeername getpgrp getppid getpriority getprotobyname \
        getprotobynumber getprotoent getpwent getpwnam getpwuid getservbyname getservbyport \
        getservent getsockname getsockopt given glob gmtime goto grep hex import index int ioctl \
        join keys kill last lc lcfirst length link listen localtime lock log lstat map mkdir msgctl \
        msgget msgrcv msgsnd new next no oct open opendir ord pack package pipe pop pos print printf \
        prototype push rand read readdir readline readlink readpipe recv redo ref rename require \
        reset return reverse rewinddir rindex rmdir say scalar seek seekdir select semctl semget \
        semop send setgrent sethostent setnetent setpgrp setpriority setprotoent setpwent setservent \
        setsockopt shift shmctl shmget shmread shmwrite shutdown sin sleep socket socketpair sort \
        splice split sprintf sqrt srand stat state study sub substr symlink syscall sysopen sysread \
        sysseek system syswrite tell telldir tie tied time times truncate uc ucfirst umask undef \
        unlink unpack unshift untie use utime values vec wait waitpid wantarray warn when write").contains(word) {
        Some(Kind::Keyword)
    } else if words!("local my our").contains(word) {
        Some(Kind::Definition)
    } else if words!("-> ++ -- ** =~ !~ * / % x + - . << >> < > <= >= lt gt le ge == != <=> eq ne cmp ~~ & | ^ && \
        || // .. ... ? : = += -= *= , => :: not and or xor").contains(word) {
        Some(Kind::Operator)
    } else if words!("BEGIN END PRINT PRINTF GETC READ READLINE DESTROY TIE TIEHANDLE UNTIE STDIN STDIN_TOP STDOUT \
        STDOUT_TOP STDERR STDERR_TOP $ARG $_ @ARG @_ $LIST_SEPARATOR $\" $PROCESS_ID $PID $$ \
        $REAL_GROUP_ID $GID $( $EFFECTIVE_GROUP_ID $EGID $) $PROGRAM_NAME $0 $SUBSCRIPT_SEPARATOR \
        $SUBSEP $; $REAL_USER_ID $UID $< $EFFECTIVE_USER_ID $EUID $> $a $b $COMPILING $^C $DEBUGGING \
        $^D ${^ENCODING} $ENV %ENV $SYSTEM_FD_MAX $^F @F ${^GLOBAL_PHASE} $^H %^H @INC %INC \
        $INPLACE_EDIT $^I $^M $OSNAME $^O ${^OPEN} $PERLDB $^P $SIG %SIG $BASETIME $^T ${^TAINT} \
        ${^UNICODE} ${^UTF8CACHE} ${^UTF8LOCALE} $PERL_VERSION $^V ${^WIN32_SLOPPY_STAT} \
        $EXECUTABLE_NAME $^X $1 $MATCH $& ${^MATCH} $PREMATCH $` ${^PREMATCH} $POSTMATCH $' \
        ${^POSTMATCH} $LAST_PAREN_MATCH $+ $LAST_SUBMATCH_RESULT $^N @LAST_MATCH_END @+ \
        %LAST_PAREN_MATCH %+ @LAST_MATCH_START @- %LAST_MATCH_START %- $LAST_REGEXP_CODE_RESULT $^R \
        ${^RE_DEBUG_FLAGS} ${^RE_TRIE_MAXBUF} $ARGV @ARGV ARGV ARGVOUT $OUTPUT_FIELD_SEPARATOR $OFS \
        $, $INPUT_LINE_NUMBER $NR $. $INPUT_RECORD_SEPARATOR $RS $/ $OUTPUT_RECORD_SEPARATOR $ORS \
        $\\ $OUTPUT_AUTOFLUSH $| $ACCUMULATOR $^A $FORMAT_FORMFEED $^L $FORMAT_PAGE_NUMBER $% \
        $FORMAT_LINES_LEFT $- $FORMAT_LINE_BREAK_CHARACTERS $: $FORMAT_LINES_PER_PAGE $= \
        $FORMAT_TOP_NAME $^ $FORMAT_NAME $~ ${^CHILD_ERROR_NATIVE} $EXTENDED_OS_ERROR $^E \
        $EXCEPTIONS_BEING_CAUGHT $^S $WARNING $^W ${^WARNING_BITS} $OS_ERROR $ERRNO $! %OS_ERROR \
        %ERRNO %! $CHILD_ERROR $? $EVAL_ERROR $@ $OFMT $# $* $ARRAY_BASE $[ $OLD_PERL_VERSION $]").contains(word) {
        Some(Kind::Builtin)
    } else {
        None
    }
}

fn is_name(c: char) -> bool {
    is_word(c) || c == '$'
}

fn is_operator(c: char) -> bool {
    ":+-^*$&%@=<>!?|/~.".contains(c)
}

/// Whether the same character starts and ends a string.
fn is_quote(c: char) -> bool {
    matches!(c, '^' | '\'' | '"' | '!' | '~' | '/')
}

/// The other end of a string that starts like this.
fn closing(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        c if is_quote(c) => c,
        _ => return None,
    })
}

/// Goes on in the line, but at most to its last character, as the original does.
fn skip(line: &mut Line, count: usize) {
    line.pos = (line.pos + count).min(line.text.len().saturating_sub(1));
}

impl Mode for Perl {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        match self.clone() {
            Perl::Code => self.code(line),
            Perl::Quoted(quoted) => self.quoted(line, quoted),
            Perl::BeforeQuoted(quoted) => {
                if line.eat_space() {
                    return None;
                }
                self.quoted(line, quoted)
            }
            Perl::Text(end) => {
                if line.is(&end) {
                    *self = Perl::Code;
                }
                line.skip_to_end();
                Some(Kind::String)
            }
        }
    }
}

impl Perl {
    fn quoted(&mut self, line: &mut Line, quoted: Quoted) -> Option<Kind> {
        *self = Perl::Quoted(quoted);
        let mut is_escaped = false;
        while let Some(c) = line.next() {
            if Some(c) == quoted.end && !is_escaped {
                if quoted.then.is_some() {
                    *self = Perl::BeforeQuoted(Quoted {
                        end: quoted.then,
                        then: None,
                        ..quoted
                    });
                } else {
                    if quoted.has_modifiers {
                        line.eat_while(|c| "goseximacplud".contains(c));
                    }
                    *self = Perl::Code;
                }
                break;
            }
            is_escaped = !is_escaped && c == '\\';
        }
        Some(quoted.kind)
    }

    fn text(&mut self, line: &mut Line, end: String) -> Option<Kind> {
        *self = Perl::Text(end);
        self.token(line)
    }

    fn code(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        if line.eat_pattern(regex!(concat!(
            r"^(\-?((\d[\d_]*)?\.\d+(e[+-]?\d+)?|\d+\.\d*)|0x[\da-fA-F_]+|0b[01_]+",
            r"|\d[\d_]*(e[+-]?\d+)?)",
        ))) {
            return Some(Kind::Number);
        }
        if line.eat_pattern(regex!("^<<(?=[_a-zA-Z])")) {
            line.eat_while(is_word);
            let end = line.current()[2..].to_owned();
            return self.text(line, end);
        }
        if line.is_at_start() && line.eat_pattern(regex!(r"^\=item(?!\w)")) {
            return self.text(line, "=cut".to_owned());
        }
        let before = line.look(-1);
        let c = line.next()?;
        let after = line.pos;
        match c {
            '"' | '\'' => {
                if before == Some('<') && line.look(-3) == Some('<') {
                    line.eat_while(is_word);
                    let end = line.current()[1..].to_owned();
                    if !end.is_empty() && line.eat(c) {
                        return self.text(line, end);
                    }
                    line.pos = after;
                }
                return self.quoted(line, Quoted::new(Some(c), Kind::String));
            }
            'q' if !before.is_some_and(is_word) => {
                if let Some(quoted) = quote_like(line) {
                    return self.quoted(line, quoted);
                }
            }
            'm' if !before.is_some_and(is_word) => {
                if let Some(end) = line.eat_if(|c| closing(c).is_some()).and_then(closing) {
                    return self.quoted(line, Quoted::new(Some(end), Kind::SpecialString));
                }
            }
            's' | 'y' | 't' => {
                let is_free =
                    !before.is_some_and(|c| is_word(c) || matches!(c, '/' | '>' | ']' | '}' | ')'));
                if is_free && (c != 't' || line.eat('r')) {
                    let end = line.eat_if(|c| closing(c).is_some()).and_then(closing);
                    if end.is_some() {
                        let first = Quoted::new(end, Kind::SpecialString);
                        return self.quoted(line, Quoted { then: end, ..first });
                    }
                }
            }
            '`' => return self.quoted(line, Quoted::new(Some(c), Kind::Builtin)),
            '/' => {
                if !line
                    .last_before(line.pos - 1)
                    .is_some_and(|last| last == '~')
                {
                    return Some(Kind::Operator);
                }
                return self.quoted(line, Quoted::new(Some(c), Kind::SpecialString));
            }
            '$' => {
                if line.eat_while(is_digit)
                    || line.eat('{') && line.eat_while(is_digit) && line.eat('}')
                {
                    return Some(Kind::Builtin);
                }
                line.pos = after;
            }
            _ => {}
        }
        self.name(line, c)
    }

    /// Everything that is not a string or a number.
    fn name(&mut self, line: &mut Line, c: char) -> Option<Kind> {
        let after = line.pos;
        // After `tr` this is the `t`, as in the original.
        let before = line.look(-2);
        if matches!(c, '$' | '@' | '%') {
            let is_control = line.eat('^');
            let is_special = is_control && line.eat_if(|c| c.is_ascii_uppercase()).is_some() || {
                let is_sigil = |c| matches!(c, '@' | '$' | '%' | '&');
                !line.look(-2).is_some_and(is_sigil)
                    && line
                        .eat_if(|c| "=|\\-#?@;:&`~^![]*'\"$+.,/<>()".contains(c))
                        .is_some()
            };
            if is_special && meaning(&line.current()).is_some() {
                return Some(Kind::Builtin);
            }
            line.pos = after;
        }
        if matches!(c, '$' | '@' | '%' | '&')
            && (line.eat_while(is_name)
                || line.eat('{') && line.eat_while(is_name) && line.eat('}'))
        {
            let is_known = meaning(&line.current()).is_some();
            return Some(if is_known {
                Kind::Builtin
            } else {
                Kind::Variable
            });
        }
        if c == '#' && line.look(-2) != Some('$') {
            line.skip_to_end();
            return Some(Kind::Comment);
        }
        if is_operator(c) {
            let after = line.pos;
            line.eat_while(is_operator);
            if meaning(&line.current()).is_some() {
                return Some(Kind::Operator);
            }
            line.pos = after;
        }
        if c == '_' && line.pos == 1 {
            let rest = String::from_utf16_lossy(line.rest());
            let kind = if rest.starts_with("_END__") {
                Some(Kind::Comment)
            } else if rest.starts_with("_DATA__") {
                Some(Kind::Builtin)
            } else {
                (rest == "_C__").then_some(Kind::String)
            };
            if let Some(kind) = kind {
                return self.quoted(line, Quoted::new(Some('\0'), kind));
            }
        }
        if !is_word(c) {
            return None;
        }
        let after = line.pos;
        if before == Some('{') {
            line.eat_while(is_word);
            if line.peek() == Some('}') {
                return Some(Kind::String);
            }
            line.pos = after;
        }
        if is_digit(c) {
            return None;
        }
        if c.is_ascii_uppercase() {
            line.eat_while(|c| c.is_ascii_uppercase() || c == '_');
            if line
                .peek()
                .is_some_and(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
            {
                line.pos = after;
                line.eat_while(is_word);
            }
        } else {
            line.eat_while(is_word);
        }
        let kind = meaning(&line.current()).filter(|_| before != Some(':'));
        Some(kind.unwrap_or(Kind::Meta))
    }
}

/// After a `q`: `q()`, `qq()`, `qw()`, `qr()` and `qx()`, with any of the quotes.
fn quote_like(line: &mut Line) -> Option<Quoted> {
    let mut offset = 1;
    let kind = match line.peek()? {
        'x' | 'r' => Kind::SpecialString,
        'q' => Kind::String,
        'w' => Kind::Bracket,
        _ => {
            offset = 0;
            Kind::String
        }
    };
    let open = line.look(offset)?;
    let end = closing(open)?;
    if is_quote(open) {
        skip(line, offset as usize);
        return Some(Quoted::new(line.eat_if(|c| c == open), kind));
    }
    skip(line, offset as usize + 1);
    Some(Quoted::new(Some(end), kind))
}
