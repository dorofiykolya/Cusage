cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.10"
  sha256 arm:   "5b9d4d4517c73d770f5c14692c1d4ec49f198ab7ca9b42d5e3f8c9997c2f3d1e",
         intel: "1b1407f2cfada041afa5a7c3a79144a70747580491ae9abd7ff2c8901f2f4180"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
