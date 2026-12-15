<p align="right"><a href="README.md" lang="en">English</a> · <a href="README.zh-CN.md" lang="zh-CN">简体中文</a> · <strong>日本語</strong> · <a href="README.ko.md" lang="ko">한국어</a></p>

# Model Quicklook

Windows 用の軽快な 3D モデルビューアーです。エクスプローラーのサムネイルでモデルを探し、ドラッグ＆ドロップで形状やマテリアルを確認できます。

**Windows 10 / 11 x64**　·　[インストーラー](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/Model-Quicklook-1.5.0-Setup-x64.exe)　·　[ポータブル版](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/Model-Quicklook-1.5.0-Portable-x64.exe)　·　[SHA-256](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/SHA256SUMS.txt)

## 日本語に切り替える

初回起動時は英語で表示されます。右上の歯車をクリックし、**Language → 日本語** を選択します。設定はすぐに反映され、次回起動時も保持されます。英語、簡体字中国語、韓国語にも切り替えられます。**自動 (Windows)** を選ぶと、起動時に Windows の表示言語に合わせます。未対応の言語では英語を使用します。

![日本語の設定画面](docs/settings-ja.png)

## 基本操作

- **開く**　左上の「モデルを開く」または Ctrl + O を使います。テクスチャが見つからない場合は、上部の「再リンク」で指定できます。
- **視点**　左ドラッグで回転、右ドラッグで移動、ホイールでズームします。右上のキューブをクリックすると視点が切り替わります。F で全体表示、Home で透視投影に戻ります。
- **表示**　1 はマテリアル、2 はソリッド、3 はワイヤー、4 は重ね表示です。G でグリッドを切り替えます。
- **アニメーション**　下部でクリップを選択し、スペースキーで再生・一時停止します。
- **サムネイル**　インストーラー版で有効にできます。エクスプローラーを大アイコンまたは特大アイコンに切り替えてください。

## 対応形式と速度

GLB、glTF、FBX、OBJ、STL、PLY に加え、1.5.0 では **3MF、DAE、3DS、OFF** の静的メッシュを表示できます。3DS と MAX は異なる形式です。3MF の印刷経路や DAE のアニメーションは表示されません。

80,640 三角形の STL を開いてから初回描画コマンドを記録するまでの中央値は **29 ミリ秒** でした。アプリの起動と画面への表示時間は含みません。[計測条件と対応範囲](README.md#performance)をご確認ください。

[ソースからのビルド](README.md#build-from-source)　·　[MIT ライセンス](LICENSE)　·　[フォントライセンス](assets/fonts/OFL.txt)
