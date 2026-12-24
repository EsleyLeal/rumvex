# Política de segurança

O Rumvex lida com credenciais e acesso a equipamentos de rede. Levamos vulnerabilidades a sério.

## Como reportar
**Não abra issue pública para vulnerabilidades.**
Reporte de forma privada pelo **GitHub Security Advisories** deste repositório (aba **Security → Report a vulnerability**). A falha fica privada até existir correção.

Inclua: versão, sistema operacional, passos para reproduzir e impacto.

## Escopo
- Vazamento de credenciais (senhas, chaves, passphrases)
- Falhas na verificação de host key SSH
- Escalada via IPC entre interface e backend
- Execução de código a partir de conteúdo remoto (saída de terminal, arquivos SFTP)

## Versões suportadas
A versão mais recente publicada (a partir da 0.1.0). O projeto está em desenvolvimento ativo (0.x).
