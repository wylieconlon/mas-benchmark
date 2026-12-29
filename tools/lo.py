"""Turns on "lo", the computer talking to itself, in a sandbox without network. XMage reads its cards that way."""
import fcntl, socket, struct

GET_FLAGS, SET_FLAGS, UP = 0x8913, 0x8914, 1
with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
    flags = struct.unpack('16sh', fcntl.ioctl(s, GET_FLAGS, struct.pack('16sh', b'lo', 0) + bytes(22))[:18])[1]
    fcntl.ioctl(s, SET_FLAGS, struct.pack('16sh', b'lo', flags | UP) + bytes(22))
