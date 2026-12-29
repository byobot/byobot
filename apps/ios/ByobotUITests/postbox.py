"""A mail service that keeps every message: python3 postbox.py PORT FILE"""

import socketserver
import sys

ANSWERS = {"EHLO": "250 AUTH PLAIN", "AUTH": "235 in", "DATA": "354 go on", "QUIT": "221 bye"}


class Postbox(socketserver.StreamRequestHandler):
    def handle(self):
        self.say("220 ready")
        while line := self.rfile.readline().decode().strip():
            word = line.split()[0]
            self.say(ANSWERS.get(word, "250 ok"))
            if word == "DATA":
                with open(sys.argv[2], "a") as kept:
                    while (part := self.rfile.readline().decode().rstrip()) != ".":
                        print(part, file=kept)
                    print(end="\f", file=kept)
                self.say("250 ok")

    def say(self, answer):
        self.wfile.write(f"{answer}\r\n".encode())


socketserver.ThreadingTCPServer(("127.0.0.1", int(sys.argv[1])), Postbox).serve_forever()
