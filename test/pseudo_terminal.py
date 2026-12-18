import os
import pty
import sys

master, slave = pty.openpty()
os.write(master, sys.stdin.buffer.read())
os.dup2(slave, 0)
os.set_inheritable(master, True)
os.execv(sys.argv[1], sys.argv[1:])
