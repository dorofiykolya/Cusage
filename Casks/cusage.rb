cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.7"
  sha256 arm:   "ec1d2ba4ae40a8738ef44dead0271b6b1751d53ceb3a3c85be17089f82d5a598",
         intel: "12f643265767054edc9ffc97c807bcd86a40ec82ea8be0f3144660f24acf049b"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
