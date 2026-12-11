# Status do projeto

O Lume é distribuído para Arch Linux pelo pacote `lume-shell`, sob licença MIT.
O código atual está em `main`; tags Git definem as versões públicas. Consulte
o [guia do pacote](../packaging/arch/README.md) para instalação e release.

- **Próxima revisão visual:** concluir P0-01 do [plano visual](plans/design-plan.md):
  testar calendário e popup de atualizações na sessão instalada, inclusive
  retomada da suspensão, interação e resultado após reabrir.
- **Qualidade remota:** CI de PR está ativo inclusive para branches empilhadas;
  a validação offline completa continua sendo o gate de integração e release.
- **Distribuição e temas:** ainda falta conferir o pacote em uma sessão Arch
  recém-instalada e validar GTK4/libadwaita e recarga de aplicativos abertos.
- **Desempenho:** a [auditoria](plans/security-performance-audit.md) registra as
  correções de segurança e memória e as medições que ainda faltam. A versão
  instalada localmente não define o estado da release pública.
- **Eficiência de desenvolvimento:** entregas de implementação pelas PRs #54–#59.
  O fluxo agora tem instruções e mapa por tarefa, catálogo de interfaces,
  validação por escopo, ciclo compartilhado de settings, execução limitada de
  ações, painéis de aparência/wallpaper localizados e adaptadores Qt/KDE separados.
- **Verificação gráfica do Theme Studio:** testes QML e lint passaram, mas foco,
  navegação por teclado e aparência ainda precisam ser conferidos em uma sessão
  gráfica real; este ambiente não expôs uma sessão de desktop.
- **Manutenção futura:** outras extrações de adaptadores GTK/libadwaita, terminal,
  compositor e greeter ficam como manutenção ordinária. Esta conclusão não
  demonstrou benefício concreto suficiente para ampliar a refatoração agora.

Planos de [Spotlight](plans/spotlight-raycast-plan.md), [cores do wallpaper](plans/wallpaper-color-plan.md),
[barra](plans/bar-flexibility-plan.md) e [Wayland](plans/wayland-backend-plan.md) só se aplicam
quando a mudança atingir esses recursos. Detalhes de implementação ficam nos
guias de domínio; este arquivo apenas aponta o próximo trabalho.
