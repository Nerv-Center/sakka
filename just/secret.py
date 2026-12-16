r"""Per-user store for the CLI credentials (API keys, tokens) `just` recipes need.

One file outside every repository holds them: %APPDATA%\monodev\secrets.env on
Windows, $XDG_CONFIG_HOME/monodev/secrets.env (default ~/.config/monodev/) on
other systems. Each line is blank, a # comment, NAME=value or
NAME:dpapi=blob. A value is everything after the first "=", taken verbatim: no
quotes, escapes or inline comments.

On Windows each value is encrypted with DPAPI for the current user and stored
as NAME:dpapi=<base64 of the DPAPI blob>, so a copy of the file (a backup, a
sync) holds no value in clear text. Only that Windows account on this machine
can decrypt it; a process running as that account can. NAME=value lines from
before encryption are still read, and the first command that loads the store
rewrites them encrypted. `list` and `remove` decrypt nothing, and `run`
decrypts only the names it was given. Other systems store NAME=value, guarded
by the file's 0600 mode.

No command prints a value. Output names secrets by NAME, and errors cite line
numbers, never line text. `run` is the only way a value leaves the file: into
the environment of the one command it starts.

    python just/secret.py set NAME...      prompt for each value, or read one piped value
    python just/secret.py list             print the stored names
    python just/secret.py remove NAME...
    python just/secret.py import NAME...   copy user environment variables
    python just/secret.py run NAME... -- COMMAND [ARG...]
"""
from __future__ import annotations

import base64
import binascii
import contextlib
from collections.abc import Callable, Iterator, Mapping
import getpass
import inspect
import os
from pathlib import Path, PurePosixPath, PureWindowsPath
import re
import shutil
import subprocess
import sys
import tempfile
from typing import Protocol

NAME = re.compile(r"[A-Z_][A-Z0-9_]*")
ENCRYPTED = ":dpapi"  # between NAME and "=" on an encrypted line
ENTRY = re.compile(rf"({NAME.pattern})({ENCRYPTED})?=(.*)")
CRYPTPROTECT_UI_FORBIDDEN = 0x1
ACTIONS = ("set", "list", "remove", "import", "run")
BATCH_SPECIAL = '&|<>^%"\r\n'
USAGE = """\
usage: secret.py set NAME...      store values typed at a hidden prompt, or one piped value
       secret.py list             print the stored names
       secret.py remove NAME...   delete stored names
       secret.py import NAME...   copy user environment variables into the store
       secret.py run NAME... -- COMMAND [ARG...]
                                  run COMMAND with the named values in its environment"""


class SecretError(Exception):
    """A failure printed as `! item  message`, then `action` on its own line.

    Built from names, paths and line numbers only, so printing it never
    discloses a value.
    """

    def __init__(self, item: str, message: str, action: str | None = None, code: int = 1) -> None:
        super().__init__(f"{item}  {message}")
        self.item = item
        self.message = message
        self.action = action
        self.code = code


class RetryPrompt(Exception):
    """Input at a prompt that can't be a value; the prompt asks again."""


def store_path(platform: str, env: Mapping[str, str]) -> Path:
    """The store file for this user. `platform` is a sys.platform value.

    The folder must be absolute: a relative one would put the store inside
    whatever directory a command runs in, such as a repository. A relative
    XDG_CONFIG_HOME is ignored, as the XDG spec says.
    """
    if platform == "win32":
        variable, flavour, below = "APPDATA", PureWindowsPath, ()
    else:
        xdg = env.get("XDG_CONFIG_HOME", "")
        if xdg and PurePosixPath(xdg).is_absolute():
            return Path(xdg, "monodev", "secrets.env")
        variable, flavour, below = "HOME", PurePosixPath, (".config",)
    base = env.get(variable, "")
    if not base:
        raise SecretError("secret", f"{variable} is not set")
    if not flavour(base).is_absolute():
        raise SecretError("secret", f"{variable} is not an absolute path")
    return Path(base, *below, "monodev", "secrets.env")


class Cipher(Protocol):
    """Encrypts store values. unprotect raises OSError when it can't decrypt."""

    def protect(self, data: bytes) -> bytes: ...

    def unprotect(self, data: bytes) -> bytes: ...


class Dpapi:
    """CryptProtectData and CryptUnprotectData from crypt32, scoped to the
    current user (no CRYPTPROTECT_LOCAL_MACHINE), never showing a prompt."""

    def protect(self, data: bytes) -> bytes:
        return dpapi(data, protect=True)

    def unprotect(self, data: bytes) -> bytes:
        return dpapi(data, protect=False)


def dpapi(data: bytes, protect: bool) -> bytes:
    """Run one DPAPI call on `data`; raise OSError with Windows' message on failure."""
    if sys.platform != "win32":
        raise OSError("DPAPI is only available on Windows")
    import ctypes
    from ctypes import wintypes

    class Blob(ctypes.Structure):
        _fields_ = [("cbData", wintypes.DWORD), ("pbData", ctypes.POINTER(ctypes.c_char))]

    crypt32 = ctypes.WinDLL("crypt32", use_last_error=True)
    local_free = ctypes.WinDLL("kernel32", use_last_error=True).LocalFree
    local_free.argtypes = (ctypes.c_void_p,)
    local_free.restype = ctypes.c_void_p
    function = crypt32.CryptProtectData if protect else crypt32.CryptUnprotectData
    # The second parameter is an input description for Protect, an output
    # one for Unprotect; both are unused and passed as NULL.
    function.argtypes = (ctypes.POINTER(Blob), ctypes.c_void_p, ctypes.POINTER(Blob), ctypes.c_void_p,
                         ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(Blob))
    function.restype = wintypes.BOOL
    buffer = ctypes.create_string_buffer(data, len(data))
    source = Blob(len(data), ctypes.cast(buffer, ctypes.POINTER(ctypes.c_char)))
    result = Blob()
    if not function(ctypes.byref(source), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, ctypes.byref(result)):
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        return ctypes.string_at(result.pbData, result.cbData)
    finally:
        if not protect:
            ctypes.memset(result.pbData, 0, result.cbData)  # the decrypted value
        local_free(ctypes.cast(result.pbData, ctypes.c_void_p))


def platform_cipher() -> Cipher | None:
    """DPAPI on Windows. None elsewhere: values are stored as plain text
    in a 0600 file."""
    return Dpapi() if sys.platform == "win32" else None


def check_name(name: str) -> str:
    if not NAME.fullmatch(name):
        raise SecretError(name, "not a valid name: use A-Z, 0-9 and _, not starting with a digit", code=2)
    return name


@contextlib.contextmanager
def exclusive_lock(path: Path) -> Iterator[None]:
    """Hold an exclusive lock on `path`, creating the file if missing. The
    file stays empty and in place: deleting it would let a second process
    lock a new file while a third still holds the old one. On Windows,
    msvcrt.locking tries for 10 seconds, then raises OSError."""
    handle = os.open(path, os.O_RDWR | os.O_CREAT, 0o600)
    try:
        if sys.platform == "win32":
            import msvcrt
            msvcrt.locking(handle, msvcrt.LK_LOCK, 1)
            try:
                yield
            finally:
                msvcrt.locking(handle, msvcrt.LK_UNLCK, 1)
        else:
            import fcntl
            fcntl.flock(handle, fcntl.LOCK_EX)
            yield  # closing the handle releases the lock
    finally:
        os.close(handle)


class Store:
    """The store file's lines as read, plus the names this command set or
    removed. save() applies only those changes to the file as it is at save
    time, so another command's change made since the load survives, and
    comments and order are kept.

    With a cipher, put() writes encrypted lines and save() encrypts every
    plaintext line it finds. Without one, put() writes NAME=value and an
    encrypted line can't be read."""

    def __init__(self, path: Path, lines: list[str], cipher: Cipher | None) -> None:
        self.path = path
        self.cipher = cipher
        self._lines = lines
        self._changes: dict[str, str | None] = {}  # name: new line, or None to remove
        self._index: dict[str, int] = {}
        for number, line in enumerate(lines, start=1):
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            if "\0" in line:
                raise SecretError(str(path), f"line {number} holds a NUL character; fix or delete that line")
            entry = ENTRY.fullmatch(line)
            if entry is None:
                raise SecretError(str(path), f"line {number} is not NAME=value; fix or delete that line")
            if not entry.group(3).strip():
                raise SecretError(str(path), f"line {number} has no value after =; fix or delete that line")
            name = entry.group(1)
            if name in self._index:
                raise SecretError(str(path), f"line {number} repeats {name} from line "
                                             f"{self._index[name] + 1}; delete one of them")
            self._index[name] = number - 1

    @classmethod
    def load(cls, path: Path, cipher: Cipher | None) -> Store:
        """Read the store; a missing file is an empty store. utf-8-sig and
        universal newlines accept a file saved by Notepad (BOM, CRLF)."""
        try:
            text = path.read_text(encoding="utf-8-sig")
        except FileNotFoundError:
            return cls(path, [], cipher)
        except UnicodeDecodeError:
            # The decode error quotes a byte of the file, which may be a value's.
            raise SecretError(str(path), "is not UTF-8 text; save it as UTF-8") from None
        lines = text.split("\n")
        if lines[-1] == "":
            lines.pop()
        return cls(path, lines, cipher)

    def names(self) -> list[str]:
        return list(self._index)

    def plaintext_names(self) -> list[str]:
        """Names stored as NAME=value that save() would encrypt; none
        without a cipher."""
        if self.cipher is None:
            return []
        return [name for name, index in self._index.items() if not self._entry(index).group(2)]

    def _entry(self, index: int) -> re.Match[str]:
        entry = ENTRY.fullmatch(self._lines[index])
        assert entry is not None  # __init__ checked every line
        return entry

    def get(self, name: str) -> str | None:
        """The value stored for `name`, decrypted; None when it isn't stored.
        A value that can't be decrypted raises SecretError naming `name`."""
        index = self._index.get(name)
        if index is None:
            return None
        _, encrypted, stored = self._entry(index).groups()
        if not encrypted:
            return stored
        again = f"Store it again: just -g secret set {name}"
        if self.cipher is None:
            raise SecretError(name, "is encrypted with Windows DPAPI; only the Windows account that stored it "
                                    "can decrypt it", action=again)
        try:
            blob = base64.b64decode(stored, validate=True)
        except binascii.Error:
            raise SecretError(name, "the stored value is not valid base64", action=again) from None
        try:
            data = self.cipher.unprotect(blob)
        except OSError as error:
            raise SecretError(name, f"can't decrypt the stored value: {error.strerror or error}",
                              action=again) from None
        try:
            return data.decode("utf-8")
        except UnicodeDecodeError:
            raise SecretError(name, "the decrypted value is not UTF-8 text", action=again) from None

    def __contains__(self, name: str) -> bool:
        return name in self._index

    def _line(self, name: str, value: str) -> str:
        if self.cipher is None:
            return f"{name}={value}"
        blob = self.cipher.protect(value.encode("utf-8"))
        return f"{name}{ENCRYPTED}={base64.b64encode(blob).decode('ascii')}"

    def put(self, name: str, value: str) -> bool:
        """Set a value; True when it replaced one. A line break would let a
        value write a second entry, so callers check values first and this
        refuses any that slips through."""
        check_name(name)
        if any(c in value for c in "\r\n\0"):
            raise ValueError(f"the value for {name} holds a line break or NUL")
        try:
            value.encode("utf-8")
        except UnicodeEncodeError:
            raise ValueError(f"the value for {name} can't be saved as UTF-8") from None
        line = self._line(name, value)
        self._changes[name] = line
        return self._set_line(name, line)

    def delete(self, name: str) -> None:
        """Remove a stored name; KeyError when it isn't stored."""
        self._remove_line(name)
        self._changes[name] = None

    def _set_line(self, name: str, line: str) -> bool:
        if name in self._index:
            self._lines[self._index[name]] = line
            return True
        self._index[name] = len(self._lines)
        self._lines.append(line)
        return False

    def _remove_line(self, name: str) -> None:
        removed = self._index.pop(name)
        del self._lines[removed]
        self._index = {n: i - 1 if i > removed else i for n, i in self._index.items()}

    def save(self) -> int:
        """Apply this command's changes to the store file as it is now, and
        encrypt its plaintext lines; return how many lines it encrypted.

        Under a lock on secrets.env.lock beside the store, re-read the file,
        apply the changes, write a temp file and rename it over the store, so
        a crash leaves the old file or the new one; the temp file holds no
        plaintext value once a cipher is set. A name another command
        removed meanwhile stays removed. The lock covers only the re-read and
        the write, never a prompt. On POSIX the folder is 0700 and the file
        0600 (mkstemp's mode); on Windows both inherit the profile folder's
        permissions."""
        folder = self.path.parent
        folder.mkdir(parents=True, exist_ok=True)
        if sys.platform != "win32":
            os.chmod(folder, 0o700)
        with exclusive_lock(self.path.with_name(self.path.name + ".lock")):
            current = Store.load(self.path, self.cipher)
            for name, line in self._changes.items():
                if line is not None:
                    current._set_line(name, line)
                elif name in current._index:
                    current._remove_line(name)
            plaintext = current.plaintext_names()
            for name in plaintext:
                current._set_line(name, current._line(name, current._entry(current._index[name]).group(3)))
            handle, temp = tempfile.mkstemp(dir=folder, prefix=".secrets-", suffix=".tmp")
            try:
                with os.fdopen(handle, "w", encoding="utf-8", newline="\n") as file:
                    file.write("".join(line + "\n" for line in current._lines))
                    file.flush()
                    os.fsync(file.fileno())
                os.replace(temp, self.path)
            except BaseException:
                with contextlib.suppress(FileNotFoundError):
                    os.unlink(temp)
                raise
        self._lines, self._index, self._changes = current._lines, current._index, {}
        return len(plaintext)


def check_value(name: str, value: str, source: str) -> str:
    """Refuse a value the store can't hold as one line. `source` says where it
    came from, for the error."""
    if "\n" in value or "\r" in value:
        raise SecretError(name, f"{source} holds {len(value.splitlines())} lines; a value is one line")
    if "\0" in value:
        raise SecretError(name, f"{source} holds a NUL character")
    try:
        value.encode("utf-8")
    except UnicodeEncodeError:
        # A lone surrogate: a pasted emoji at the Windows prompt, or bytes
        # Python could not decode in a POSIX environment variable.
        raise SecretError(name, f"{source} holds text that can't be saved as UTF-8") from None
    return value


def stdin_is_terminal() -> bool:
    """Whether stdin is an interactive console that getpass can prompt on.

    On Windows isatty() is also True for the null device that Claude's tools
    attach, and getpass would then wait on a hidden console forever.
    GetConsoleMode succeeds only for a real console input handle.
    """
    stdin = sys.stdin
    if stdin is None:
        return False
    if sys.platform == "win32":
        import ctypes
        from ctypes import wintypes
        import msvcrt
        try:
            handle = msvcrt.get_osfhandle(stdin.fileno())
        except (OSError, ValueError):
            return False
        get_console_mode = ctypes.WinDLL("kernel32", use_last_error=True).GetConsoleMode
        get_console_mode.argtypes = (wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD))
        get_console_mode.restype = wintypes.BOOL
        mode = wintypes.DWORD()
        return bool(get_console_mode(handle, ctypes.byref(mode)))
    try:
        return stdin.isatty()
    except ValueError:
        return False


def read_hidden_line(prompt: str, getwch: Callable[[], str], putwch: Callable[[str], None],
                     kbhit: Callable[[], bool]) -> str:
    """One line from the Windows console, echoing * per character.

    getpass's Windows reader stores the two codes an arrow or function key
    sends as part of the value, and returns at the first line of a paste,
    leaving the rest in the console for the shell to read and run after
    exit. Here such a key, or a paste of more than one line, drops whatever
    is waiting and raises RetryPrompt. U+00E0 (à) is also the prefix code of
    those keys, so a value holding it can't be typed here; pipe it in.
    """
    def end_line() -> None:
        putwch("\r")
        putwch("\n")

    def drain() -> str:
        waiting: list[str] = []
        while kbhit():
            waiting.append(getwch())
        return "".join(waiting)

    for char in prompt:
        putwch(char)
    typed: list[str] = []
    while True:
        char = getwch()
        if char in ("\r", "\n"):
            break
        if char == "\x03":
            raise KeyboardInterrupt
        if char in ("\x00", "\xe0"):
            getwch()  # the key's scan code
            end_line()
            drain()
            raise RetryPrompt("arrow and function keys can't edit a hidden value; enter it again")
        if char == "\b":
            if typed:
                typed.pop()
                for erase in "\b \b":
                    putwch(erase)
            continue
        typed.append(char)
        putwch("*")
    end_line()
    # A blank line leaves waiting keys alone: after a stray Enter, they are
    # the value for the prompt that follows.
    if typed and drain().strip():
        raise RetryPrompt("the pasted text holds more than one line; paste one line")
    return "".join(typed)


def hidden_input(prompt: str) -> str:
    """A line typed or pasted without showing it. getpass on POSIX, where
    restoring the terminal discards unread input; echoes * per character
    where supported (3.14+) so a paste shows that something arrived."""
    if sys.platform == "win32":
        import msvcrt
        return read_hidden_line(prompt, msvcrt.getwch, msvcrt.putwch, msvcrt.kbhit)
    if "echo_char" in inspect.signature(getpass.getpass).parameters:
        return getpass.getpass(prompt, echo_char="*")
    return getpass.getpass(prompt)


def prompt_value(name: str, ask: Callable[[str], str]) -> str:
    """Ask until the answer isn't blank: a stray Enter repeats the prompt
    instead of storing an empty value."""
    while True:
        try:
            value = ask(f"Value for {name}: ").strip()
        except RetryPrompt as retry:
            print(f"! {name}  {retry}", file=sys.stderr)
            continue
        if value:
            return check_value(name, value, "the typed value")


def piped_value(names: list[str], data: bytes) -> str:
    """The value piped to `set NAME`. Windows PowerShell 5.1 adds a BOM and
    both PowerShells add CRLF when piping to a program; both are dropped."""
    try:
        value = data.decode("utf-8-sig").strip()
    except UnicodeDecodeError:
        raise SecretError(names[0], "standard input is not UTF-8 text") from None
    if not value:
        raise SecretError("secret set", "no terminal and nothing on standard input",
                          action="Run in a terminal: just -g secret set " + " ".join(names))
    if len(names) != 1:
        raise SecretError("secret set", f"piped input sets one name; got {len(names)}", code=2)
    return check_value(names[0], value, "standard input")


def store_values(store: Store, values: dict[str, str]) -> int:
    replaced = {name: store.put(name, value) for name, value in values.items()}
    store.save()
    for name, was_replaced in replaced.items():
        print(f"✓ {name}  {'replaced' if was_replaced else 'stored'} in {store.path}")
    return 0


def cmd_set(store: Store, names: list[str], read_value: Callable[[str], str]) -> int:
    """Collect every value first, then write once, so an interrupted prompt
    stores nothing."""
    values: dict[str, str] = {}
    try:
        for name in names:
            values[name] = read_value(name)
    except (KeyboardInterrupt, EOFError):
        print(file=sys.stderr)  # end the prompt's line
        raise SecretError("secret set", "interrupted; nothing stored", code=130) from None
    return store_values(store, values)


def read_registry_value(subkey: str, name: str) -> str | None:
    """A string value under HKEY_CURRENT_USER\\<subkey>, with %VARIABLES%
    expanded for REG_EXPAND_SZ. None when the key or value is missing or
    isn't a string."""
    if sys.platform != "win32":
        return None
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, subkey) as key:
            value, kind = winreg.QueryValueEx(key, name)
    except FileNotFoundError:
        return None
    if kind == winreg.REG_EXPAND_SZ:
        return winreg.ExpandEnvironmentStrings(value)
    return value if kind == winreg.REG_SZ else None


def read_user_env(name: str) -> str | None:
    """A user environment variable as the user set it. On Windows that is
    HKCU\\Environment: a process started before the variable was set has no
    copy of it in its own environment."""
    if sys.platform == "win32":
        return read_registry_value("Environment", name)
    return os.environ.get(name)


def cmd_import(store: Store, names: list[str], read: Callable[[str], str | None]) -> int:
    """Copy user environment variables into the store, all or none. The
    variables stay set."""
    found = {name: read(name) for name in names}
    missing = [name for name, value in found.items() if value is None]
    if missing:
        raise SecretError(", ".join(missing), "no user environment variable by that name")
    values: dict[str, str] = {}
    for name, value in found.items():
        value = (value or "").strip()
        if not value:
            raise SecretError(name, "the user environment variable is empty")
        values[name] = check_value(name, value, "the user environment variable")
    return store_values(store, values)


def find_program(name: str, path: str | None) -> str | None:
    """shutil.which without Windows' search of the current directory.
    PowerShell, the recipes' shell, starts nothing from there without .\\,
    so `run` must not hand secrets to a program it found there."""
    key = "NoDefaultCurrentDirectoryInExePath"
    if sys.platform != "win32" or os.path.dirname(name) or key in os.environ:
        return shutil.which(name, path=path)
    os.environ[key] = "1"
    try:
        return shutil.which(name, path=path)
    finally:
        del os.environ[key]


def check_batch_arguments(program: str, args: list[str]) -> None:
    """cmd.exe parses the command line of a .cmd or .bat file: & starts a
    second command and %NAME% expands a variable, possibly a secret, into
    the command line. Refuse the characters it would act on."""
    suffix = Path(program).suffix.lower()  # which() takes the case from PATHEXT: .CMD
    if sys.platform != "win32" or suffix not in (".cmd", ".bat"):
        return
    for arg in args:
        for char in arg:
            if char in BATCH_SPECIAL:
                shown = "line break" if char in "\r\n" else char
                raise SecretError("secret run", f"{Path(program).stem}{suffix} is a batch file; cmd.exe would act "
                                                f"on the {shown} in an argument", code=2)


def cmd_run(store: Store | None, names: list[str], command: list[str], env: Mapping[str, str]) -> int:
    """Start `command` with the named secrets added to `env`; exit with its code.

    A name resolves to its store value, else to a non-empty value `env`
    already has, such as a token a CI job injects. The store wins when both
    have it, so a leftover variable can't shadow a rotated key. Other store
    entries stay out of the child's environment. Without a store, every
    name comes from `env`.
    """
    stored = [name for name in names if name in store] if store is not None else []
    missing = [name for name in names if name not in stored and not env.get(name)]
    if missing:
        where = f"{store.path} or the environment" if store is not None else "the environment"
        raise SecretError("secret run", f"{', '.join(missing)} not in {where}",
                          action=f"Run: just -g secret set {' '.join(missing)}")
    # which() applies PATHEXT, so .cmd shims such as pnpm start on Windows.
    program = find_program(command[0], env.get("PATH"))
    if program is None:
        raise SecretError("secret run", f"{command[0]} not found on PATH", code=127)
    check_batch_arguments(program, command[1:])
    child_env = dict(env)
    if store is not None:
        for name in stored:  # decrypted last, once the command is known to start
            value = store.get(name)
            assert value is not None  # `stored` holds only names in the store
            child_env[name] = value
    child = subprocess.Popen([program, *command[1:]], env=child_env)
    while True:
        try:
            code = child.wait()
            break
        except KeyboardInterrupt:
            continue  # the child got the same Ctrl+C; its exit code says how it ended
    # A child killed by signal N reports -N; shells report 128 + N.
    return 128 - code if code < 0 else code


def cmd_list(store: Store) -> int:
    names = store.names()
    if not names:
        print(f"0 secrets in {store.path}")
    for name in names:
        print(name)
    return 0


def cmd_remove(store: Store, names: list[str]) -> int:
    missing = [name for name in names if name not in store]
    if missing:
        raise SecretError(", ".join(missing), f"not stored in {store.path}")
    for name in names:
        store.delete(name)
    store.save()
    for name in names:
        print(f"✓ {name}  removed from {store.path}")
    return 0


def parse_names(action: str, args: list[str]) -> list[str]:
    """Validated names in the order given, without repeats."""
    if not args:
        raise SecretError(f"secret {action}", "needs at least one NAME", code=2)
    return [check_name(name) for name in dict.fromkeys(args)]


def split_command(args: list[str]) -> tuple[list[str], list[str]]:
    """`NAME... -- COMMAND [ARG...]` as (names, command)."""
    if "--" not in args:
        raise SecretError("secret run", "missing -- between the names and the command", code=2)
    split = args.index("--")
    if split == len(args) - 1:
        raise SecretError("secret run", "no command after --", code=2)
    return args[:split], args[split + 1:]


def load_store(path: Path) -> Store:
    """Load the store, first encrypting any plaintext lines in it. A store
    that can't be rewritten is still used as read: the command goes on."""
    store = Store.load(path, platform_cipher())
    if store.plaintext_names():
        try:
            count = store.save()
        except OSError as error:
            print(f"! secret  plaintext values in {path} not encrypted: {error}", file=sys.stderr)
        else:
            print(f"✓ secret  encrypted {count} plaintext value{'' if count == 1 else 's'} in {path}",
                  file=sys.stderr)
    return store


def run_action(action: str, args: list[str]) -> int:
    if action not in ACTIONS:
        raise SecretError("secret", f"unknown action {action}; use {', '.join(ACTIONS[:-1])} or {ACTIONS[-1]}",
                          code=2)
    if action == "list":
        if args:
            raise SecretError("secret list", "takes no names", code=2)
        return cmd_list(load_store(store_path(sys.platform, os.environ)))
    command: list[str] = []
    if action == "run":
        args, command = split_command(args)
    names = parse_names(action, args)
    try:
        path = store_path(sys.platform, os.environ)
    except SecretError:
        # A CI job may have no home folder; names it injects need no store.
        if action == "run" and all(os.environ.get(name) for name in names):
            return cmd_run(None, names, command, os.environ)
        raise
    store = load_store(path)
    if action == "set":
        if stdin_is_terminal():
            return cmd_set(store, names, lambda name: prompt_value(name, hidden_input))
        data = sys.stdin.buffer.read() if sys.stdin is not None else b""  # None: stdin closed
        value = piped_value(names, data)
        return cmd_set(store, names, lambda name: value)
    if action == "remove":
        return cmd_remove(store, names)
    if action == "import":
        return cmd_import(store, names, read_user_env)
    return cmd_run(store, names, command, os.environ)


def main(argv: list[str] | None = None) -> int:
    # A store path can hold characters a legacy console code page cannot
    # encode (this machine defaults to cp932); degrade the character, not
    # the command. Only a real text stream has reconfigure().
    for stream in (sys.stdout, sys.stderr):
        reconfigure = getattr(stream, "reconfigure", None)
        if reconfigure is not None:
            with contextlib.suppress(ValueError):
                reconfigure(errors="replace")
    args = sys.argv[1:] if argv is None else argv
    if args and args[0] in ("-h", "--help"):
        print(USAGE)
        return 0
    action, rest = (args[0], args[1:]) if args else ("list", [])
    try:
        return run_action(action, rest)
    except SecretError as error:
        print(f"! {error.item}  {error.message}", file=sys.stderr)
        if error.action:
            print(error.action, file=sys.stderr)
        return error.code
    except OSError as error:
        print(f"! secret  {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
