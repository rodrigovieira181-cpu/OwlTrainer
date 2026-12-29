# GTADB/Fandom data archive — OwlTrainer

Arquivado em 2026-12-29 (America/Bahia), a pedido de Rodrigo ("Só os 3 primeiros"
da análise GTADB/Fandom). Nada compilado; dados guardados para a 0.4.
Itens 4 (liveries/rodas) e 5 (colecionáveis) NÃO arquivados — não escolhidos.

## Licença / crédito
- gtadb.net NÃO declara licença de reuso. O CC BY 4.0 citado antes é do
  gtadb.ORG (mapa/landmarks), não do gtadb.net. Arquivo de fatos com crédito.
- Fandom/GTA Wiki: texto CC BY-SA; imagens de jogo são da Rockstar (fair use).
- Crédito proposto no About/notices do mod:
  "Vehicle/weapon/radio data: GTADB (gtadb.net) and GTA Wiki
  (gta.fandom.com) contributors; game data © Rockstar Games."

## 1. Ratings de veículo — vehicle-ratings.json/.tsv
- Fonte: https://gtadb.net/vehicles/native-ratings/ + páginas de modelo
  https://gtadb.net/gta-6/vehicles/<modelo>/
- 387 registros: 178 modelos padrão + 209 variantes nomeadas/standout.
  Stats 0–10 (speed/acceleration/asphalt/off-road/strength), menu nativo
  GTA VI, Xbox Series 1.0.2.1, export 2026-12-04. Nenhum dado GTA Online
  (preço etc.) arquivado. Ausente = null/vazio (14 células em 10 registros).
- Cobertura do nosso catálogo de 327: 170 confirmados (52,0%),
  175 com 5 prováveis marcados. Variantes: 207/209 ligadas ao base.
- Tamanhos: JSON 526.938 B, TSV 138.701 B.
- Detalhe: _fragment-vehicle-ratings.md

## 2. Rádio/músicas — radio.json/.tsv
- Fontes: https://gtadb.net/gta-6/music/ (+23 páginas de estação) e
  https://gta.fandom.com/wiki/Radio_Stations_in_GTA_VI (API MediaWiki).
- Estações: GTADB 23 × Fandom 25 → união 25.
- Músicas (estação×faixa, sem talk): GTADB 637, Fandom 921, união 924
  (634 ambas + 3 só GTADB + 287 só Fandom). Talk: 5 programas à parte.
  O "704" do GTADB é catálogo total (rádio+álbum+score+trailer).
- SEM hash de faixa: nenhuma fonte fornece; nenhum inventado.
  Só estação+artista+título para display/busca.
- Dúvidas marcadas linha a linha (162 notas): ex. 69/110 da Worldwide FM
  sob "Club Mixes" no wikitext Fandom, preservado sem correção inventada.
- Tamanhos: JSON 435.257 B, TSV 64.455 B (929 linhas + cabeçalho).
- Detalhe: _fragment-radio.md

## 3. Componentes + stats de arma — weapon-components.*, weapon-stats.*
- Fonte: https://gtadb.net/gta-6/weapon-customization/ e
  https://gtadb.net/gta-6/weapons/<slug>/ (só seção native GTA VI).
- Componentes: 749 referências de 667 itens distintos por hash,
  34 famílias, 24 categorias (item, hash, slot, model refs, categoria).
- Stats: 208 armas; ratings 0–10 em 126/208, specs em 125/208,
  hash publicado só 22/208. Ausente = null/vazio, fonte por campo.
- Cruzamento weapons.tsv (113 bases), tudo provável por nome
  (hash GTADB = joaat WEAPON_*, não bate com hash-base do tsv):
  componentes 34/113 bases; ratings 42/69 probable_base.
- Tamanhos: components JSON 861.567 B / TSV 217.975 B;
  stats JSON 601.002 B / TSV 52.816 B.
- Detalhe: _fragment-weapons.md

## Método
Sequencial, pausa 0,55–0,8 s, UA `OwlTrainer-archiver/0.1`, tudo HTTP 200,
sem 403/429. Total da pasta: ~2,9 MB.
