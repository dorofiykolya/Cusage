cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.7.0"
  sha256 arm:   "8c26ae40e902f5a053045f35d23c59ca8bba61e48cbd64636c1c74fd2060b66e",
         intel: "d34bea1226fc2dcf198ec27b25f3c600c76c7e68226196cc5e214a108d0f90ea"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
