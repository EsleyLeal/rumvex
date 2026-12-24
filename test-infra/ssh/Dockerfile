# Servidor OpenSSH SÓ PARA TESTES de integração do Rumvex (Fase 2, etapa 3).
# Usuário e senha abaixo são públicos de propósito: o container só escuta em 127.0.0.1.
FROM alpine:3.25.1

# openssh-server-pam: sshd com PAM (keyboard-interactive). Versão vista em 2026-12-16: 10.6_p2.
RUN apk add --no-cache openssh-server-pam \
    && ssh-keygen -A \
    && adduser -D -s /bin/sh rumvex \
    && echo "rumvex:rumvex-teste" | chpasswd \
    && adduser -D -s /bin/sh rumvex-kbd \
    && echo "rumvex-kbd:rumvex-teste" | chpasswd \
    && mkdir -p /home/rumvex/.ssh \
    && chown -R rumvex:rumvex /home/rumvex/.ssh \
    && chmod 700 /home/rumvex/.ssh

COPY sshd_config sshd_config_legacy /etc/ssh/

EXPOSE 22
# -D: primeiro plano; -e: log no stderr (docker logs).
CMD ["/usr/sbin/sshd.pam", "-D", "-e"]
