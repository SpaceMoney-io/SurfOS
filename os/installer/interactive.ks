# SPDX-License-Identifier: GPL-3.0-or-later
# Interactive install. The disk passphrase and the first account are entered
# at install time. Nothing in this file is a credential.
text
rootpw --lock
zerombr
clearpart --all --initlabel
autopart --type=lvm --encrypted
selinux --enforcing
reboot
