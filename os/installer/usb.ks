# SPDX-License-Identifier: GPL-3.0-or-later
# Shipped kickstart fragment. It does not clear a disk. The live installer
# writes a disk only after the operator types ERASE.
text
lang en_US.UTF-8
keyboard us
timezone UTC --utc
rootpw --lock
selinux --enforcing
reboot
%pre --erroronfail
#!/bin/bash
echo "installer confirmation program was not inserted" >&2
exit 1
%end
%include /tmp/surfos-confirmed.ks
