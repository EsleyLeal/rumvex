# Servidor Telnet SÓ PARA TESTES de integração do Rumvex.
# Usuário e senha abaixo são públicos de propósito: o container só escuta em 127.0.0.1.
FROM alpine:3.25.1

RUN apk add --no-cache busybox-extras \
    && adduser -D -s /bin/sh rumvex \
    && echo "rumvex:rumvex-teste" | chpasswd

EXPOSE 23
# -F: primeiro plano.
CMD ["telnetd", "-F", "-l", "/bin/login"]
