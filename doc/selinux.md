# SELinux and AppArmor

SELinux (on Fedora and openSUSE) and AppArmor (on Debian) are extra guards. They decide what a
program may touch, even when the normal file permissions would allow it.

**Tuxplace ships no rules of its own, and it doesn't need any.** All of our programs run as you,
inside your login. Both systems treat that as "unconfined", which means the normal
permissions decide.

The parts that talk to guarded programs:

| Part | What it does | Who guards it |
|---|---|---|
| `tp-lock` | Checks your password through PAM | PAM's own `unix_chkpwd` helper reads the password file, and the distro's rules already allow that |
| `tp-polkit` | Sends your password to polkit | polkit's helper, which comes with its own rules |
| `tp-wm` | Opens the graphics card and the keyboard | logind hands them over |

If something still gets blocked, look for it like this:

```sh
sudo ausearch -m avc -ts recent       # SELinux
sudo journalctl -k | grep apparmor    # AppArmor
```

If you install into a folder in your home and SELinux complains about the labels, this fixes
them:

```sh
sudo restorecon -Rv /usr/local
```
