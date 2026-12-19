"""A SOCKS5 stub for web/tests/proxy.sh: accepts CONNECT by name only (ATYP 3), logs the name, connects to 127.0.0.1
on the same port. It proves a client sends names through the proxy and never resolves or dials them itself."""
import socket, sys, threading

def pipe(a, b):
    try:
        while (d := a.recv(65536)):
            b.sendall(d)
    except OSError:
        pass
    finally:
        for x in (a, b):
            try:
                x.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

def handle(c, log):
    if c.recv(3) != b'\x05\x01\x00':
        return c.close()
    c.sendall(b'\x05\x00')
    h = c.recv(5)
    if h[:4] != b'\x05\x01\x00\x03':
        log.write('REFUSED non-name target\n'); log.flush()
        return c.close()
    name = c.recv(h[4]).decode()
    port = int.from_bytes(c.recv(2), 'big')
    log.write(f'CONNECT {name}:{port}\n'); log.flush()
    u = socket.create_connection(('127.0.0.1', port))
    c.sendall(b'\x05\x00\x00\x01' + b'\x00' * 6)
    threading.Thread(target=pipe, args=(c, u), daemon=True).start()
    pipe(u, c)

s = socket.socket()
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(('127.0.0.1', int(sys.argv[1])))
s.listen(16)
log = open(sys.argv[2], 'a')
while True:
    c, _ = s.accept()
    threading.Thread(target=handle, args=(c, log), daemon=True).start()
