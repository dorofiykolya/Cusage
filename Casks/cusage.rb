cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.4.5"
  sha256 arm:   "3f4d9c45905ed8bbf7a49d8950a8743f43f1e0bf931697c100b2401b8224b3d5",
         intel: "ab7184b7f29e4fc5d5d6caec54faeb97f5f744db3667d356c6b49c0319c4c559"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
