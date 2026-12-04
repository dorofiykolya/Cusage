cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.11.4"
  sha256 arm:   "d1536aa5fbb13b1ed294c1148f234009d33f09a887cef573e35a49322d2a1fb3",
         intel: "70e4737bfa21aae4cd50ccf535d4a719d1306e889d234a7a4cd48ac10f30636d"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
