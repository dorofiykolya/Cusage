cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.6"
  sha256 arm:   "2f42c999f2b06a3f4f80b03a243f00268f8fb678624ee5d6be1d37e015309b81",
         intel: "e13d3730430d643d2b4f0755b2bd0538d8b365824fce43380c886b02e07bcfcb"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
