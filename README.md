# Casulo

Um gerenciador de máquinas virtuais para Linux, minimalista, feito para
substituir o virt-manager no dia a dia. Usa o **libvirt** (as mesmas VMs do
virt-manager) e é escrito em Rust com a interface [iced](https://iced.rs).

## O que ele faz

- **Máquinas**: ligar, desligar, reiniciar, forçar, pausar, hibernar
  (managed save) e início automático; CPU, disco e rede ao vivo com gráficos
  dos últimos 2 minutos; atualização instantânea pelos eventos do libvirt.
- **Criar VMs** com modelos prontos: Windows 11 (UEFI, Secure Boot e TPM 2.0),
  Windows 10, Windows 7 e Linux.
- **Console embutido** (VNC local, sem porta de rede) com teclado por
  scancode, ou abrir no **virt-viewer** (SPICE).
- **Hardware**: editar vCPUs e memória; adicionar e remover discos, CD/DVD,
  placas de rede, dispositivos USB e PCI (passthrough); trocar ou ejetar ISO;
  mudar disco e rede para **VirtIO** com snapshot de segurança.
- **Snapshots** (inclusive com a VM ligada), **clonar**, **renomear**,
  **editar o XML** e **apagar** (com ou sem os discos).
- **Redes virtuais**: ativar, parar, criar (NAT ou isolada) e apagar.
- **Discos**: pools de armazenamento, espaço usado e quais VMs usam cada arquivo.
- **Pastas compartilhadas** com as VMs via **Samba**, com um assistente que
  configura o host (acesso restrito ao computador e às redes das VMs).
- **Conexões**: `qemu:///system`, `qemu:///session` ou hosts remotos via SSH.
- Tema claro e escuro.

## Instalar

Baixe o `.deb` da [página de releases](../../releases) e instale:

```sh
sudo apt install ./casulo_*.deb
```

O `.deb` publicado foi compilado no Ubuntu 26.04 e pede uma glibc recente
(2.43 ou mais nova). Em distribuições mais antigas, compile a partir do código
(veja abaixo).

Para usar as VMs do sistema, seu usuário precisa estar no grupo `libvirt`
(`sudo usermod -aG libvirt $USER` e entrar de novo na sessão).

Recomendados (o pacote sugere): `libvirt-daemon-system` e `qemu-system-x86`
(as VMs em si), `virt-viewer` (console SPICE), `zenity` (seletor de arquivos),
`samba` (pastas compartilhadas) e `pkexec` (configuração do Samba).

## Compilar

Precisa de Rust (edição 2024) e do `libvirt-dev`:

```sh
sudo apt install libvirt-dev pkg-config
cargo build --release          # target/release/casulo
cargo install cargo-deb && cargo deb   # target/debian/casulo_*.deb
```

## Testes

```sh
cargo test                     # unitários
cargo test -- --ignored        # contra o libvirt de verdade
```

Os testes marcados com `#[ignore]` falam com o libvirt e o Samba reais, mas
só mexem em VMs, redes e discos descartáveis chamados `casulo-teste-*`, que
eles mesmos criam e apagam.

## Licença

[MIT](LICENSE)
