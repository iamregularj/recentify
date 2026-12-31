# Recentify

[![English](https://img.shields.io/badge/English-8c877d)](README.md) [![한국어](https://img.shields.io/badge/%ED%95%9C%EA%B5%AD%EC%96%B4-8c877d)](README.ko.md) [![日本語](https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-e04a1b)](README.ja.md)

フォルダを選んでおくだけで、保存したばかりのファイルをホットキー 1 つでプロンプトに入れる macOS ツールです。

[![Download for macOS](https://img.shields.io/badge/Download%20for%20macOS-161614?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/iamregularj/recentify/releases/latest/download/Recentify.dmg) [![Website & demo](https://img.shields.io/badge/Website%20%26%20demo-e04a1b?style=for-the-badge)](https://iamregularj.github.io/recentify/?lang=ja)

ダウンロード、デスクトップ、プロジェクトフォルダなど、見張るフォルダを選びます。`⌥R` を押すとそのフォルダの最近のファイルが 1 つの一覧に並び、`↩` を押すと入力していた位置に入ります。Claude Code や Codex などのコーディングエージェントはもちろん、文字を入力できるアプリならどこでも使えます。

- **見張るフォルダは自分で決めます。** プロジェクト、受信ファイル、エージェントが書き出すフォルダなどを好きなだけ追加し、サブフォルダを含めたり、`node_modules` のようなフォルダを除外したりできます。フォルダは 9 グループまで分けられます。
- **受け取るアプリに合わせて入ります。** ターミナルにはパスとして、メッセンジャー・メール・チャットには添付ファイルとして入ります。
- **複数のファイルをまとめて。** `tab` で印を付けて一度に入れます。
- **クリップボードはそのまま。** 入れたあと、コピーしてあった内容を元に戻します。
- **Mac の中だけで動きます。** ネットワークを使わず、ファイルを変更せず、プロンプトを代わりに送信しません。

## インストール

1. [Recentify.dmg](https://github.com/iamregularj/recentify/releases/latest/download/Recentify.dmg) をダウンロードして開きます。
2. Recentify をアプリケーションフォルダにドラッグして起動します。
3. 初回起動時に macOS が **アクセシビリティ** の許可を求めます。**システム設定を開く** をクリックして Recentify をオンにします。

この許可がないと `↩` で入れられませんが、`⌘C` のコピーは使えます。Apple Silicon Mac が必要で、macOS 26 で確認しました。

## キー

| キー | 動作 |
|---|---|
| `⌥R` | ポップアップを開く |
| 文字入力 | ファイル名で検索 |
| `↩` | 入力していた位置に入れる |
| `tab` | ファイルに印を付ける(複数入れる) |
| `⌘1` ~ `⌘9` | フォルダグループを切り替える |
| `⌘C` | ファイルとしてコピー(`⌘⇧C` はパスの文字だけコピー) |
| `⌘↩` | ファイルを開く |
| `⌘R` | Finder で表示 |
| `⌘T` | 並び順を変える |
| `⌘,` | 設定 |

すべてのキーは設定で変更できます。設定では監視フォルダ、フォルダグループ、並び順、言語(English, 한국어, 日本語)も決めます。フォルダはコマンドラインからも変更できます。

```sh
recentify folders add ~/dev/my-project
```

## ソースからビルド

[Rust](https://rustup.rs) が必要です。

```sh
git clone https://github.com/iamregularj/recentify.git
cd recentify
./scripts/dev-build.sh
open target/Recentify.app
```

## ライセンス

[MIT](LICENSE)
